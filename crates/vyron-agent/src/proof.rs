//! The proof of a fix: the agent runs the tests about what it changes,
//! before and after, and reads what Test Radar knows of them. A script of a
//! shell is checked too, without running it ([`shell`]).

use crate::behind::Start;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use vyron_core::python;
use vyron_core::rust::{self, Target};
use vyron_core::script::quote;
use vyron_filesystem::made_of::leaves_out;
use vyron_understand::bats;
use vyron_understand::test_radar::{self, Kind, Outcome, Run, Within};

pub mod shell;

/// The longest the tests run.
pub const LIMIT: Duration = Duration::from_secs(300);
/// The most tests named in a list.
const MOST: usize = 12;
/// A test slower than this, in its median, is slow.
const SLOW_MS: u64 = 1000;

/// The runner of the tests of a file, by its language.
fn runner_of(file: &Path) -> Option<Kind> {
    Some(match file.extension()?.to_str()? {
        "rs" => Kind::Cargo,
        "go" => Kind::Go,
        "py" | "pyi" => Kind::Pytest,
        "ry" => Kind::Rythme,
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" | "vue" | "svelte" => Kind::Js,
        _ => return None,
    })
}

/// The command that runs the tests about `path` (relative to the root),
/// or every test without it, with the runner the project uses: that of the
/// language of the file, when the project has several.
pub fn command(root: &Path, path: Option<&str>) -> Option<String> {
    command_with(root, path, &vyron_core::script::place)
}

/// The same, where `place` says which programs there are.
pub(crate) fn command_with(
    root: &Path,
    path: Option<&str>,
    place: &dyn Fn(&str) -> Option<PathBuf>,
) -> Option<String> {
    let mut all = test_radar::suggest(root);
    let Some(path) = path
        .map(|p| p.trim().trim_start_matches("./"))
        .filter(|p| !p.is_empty() && *p != ".")
    else {
        return all.into_iter().next().map(|s| s.command);
    };
    let rel = Path::new(path);
    if shell::is_script(root, rel) {
        return shell::command(root, rel, place);
    }
    let own = match runner_of(rel) {
        // Its language is tested from the folder of its own project (a
        // site, a service, a tool), which may not be the one open.
        Some(kind) => {
            let folder = folder_of_tests(root, rel, kind)?;
            if folder != Path::new("") {
                let inside = slashed(rel.strip_prefix(folder).ok()?);
                let command = command_with(&root.join(folder), Some(&inside), place)?;
                let command = match kind {
                    Kind::Pytest => with_python_of(root, folder, command),
                    _ => command,
                };
                return Some(format!("cd {} && {command}", quote(&slashed(folder))));
            }
            // Never the runner of another language: it would prove nothing.
            all.iter().position(|s| s.kind == kind)?
        }
        None if !test_radar::kinds_of(rel).is_empty() => {
            // Their report says which ones are about it: all of them run.
            return test_radar::for_file(root, rel, &|_| true).map(|s| s.command);
        }
        None => 0,
    };
    if all.is_empty() {
        return None;
    }
    let found = all.swap_remove(own);
    let stem = rel.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    Some(match found.kind {
        Kind::Cargo => cargo(root, rel, &found.command),
        Kind::Pytest if found.command.contains(" -m unittest ") => {
            // A file of tests, or what they share, runs alone.
            let folder = rel.parent().map(slashed).unwrap_or_default();
            let alone = python::is_test_file(rel) && root.join(rel).is_file();
            if alone && let Some(name) = rel.file_name().and_then(|n| n.to_str()) {
                let start = found.command.find(" -m ")?;
                let words = python::unittest_words(root, &folder, Some(name), None);
                let words: Vec<String> = words.iter().map(|w| quote(w)).collect();
                format!("{} {}", &found.command[..start], words.join(" "))
            } else {
                // No test bears the name of the file for sure, and nothing
                // is proved by none: all of them run.
                found.command
            }
        }
        Kind::Pytest => {
            let test_file = stem.starts_with("test_") || stem.ends_with("_test");
            let full = root.join(rel);
            let folder = rel.parent().filter(|d| *d != Path::new(""));
            let name = folder.and_then(|d| d.file_name()).and_then(|n| n.to_str());
            if (test_file && full.is_file()) || full.is_dir() {
                format!("{} {}", found.command, quote(path))
            } else if stem == "conftest" {
                // What the tests of its folder share.
                match folder {
                    Some(folder) => format!("{} {}", found.command, quote(&slashed(folder))),
                    None => found.command,
                }
            } else if matches!(stem, "__init__" | "__main__") {
                // The package itself: no test bears this name.
                match name {
                    Some(name) => format!("{} -k {}", found.command, quote(name)),
                    None => found.command,
                }
            } else {
                format!("{} -k {}", found.command, quote(stem))
            }
        }
        Kind::Go => {
            let dir = if root.join(rel).is_dir() {
                Some(rel)
            } else {
                rel.parent()
            };
            let dir = dir.map(slashed).filter(|d| !d.is_empty());
            let package = dir.map_or_else(|| ".".to_owned(), |d| format!("./{d}"));
            found.command.replace("./...", &quote(&package))
        }
        // A file of tests runs alone; the tests of any other file may be
        // anywhere: all of them run.
        Kind::Rythme => {
            let full = root.join(rel);
            let tests = rel.components().any(|c| c.as_os_str() == "tests")
                && (full.is_dir() || test_radar::has_rythme_tests(&full));
            if found.command == "rythme test" && tests {
                format!("{} {}", found.command, quote(path))
            } else {
                found.command
            }
        }
        Kind::Js => {
            let name = stem.trim_end_matches(".test").trim_end_matches(".spec");
            format!("{} {}", found.command, quote(name))
        }
        // A folder of tests; those of a script are in [`shell`].
        Kind::Bats => {
            let tests = root.join(rel).is_dir() && bats::has_tests(root, path);
            let alone = tests.then(|| bats::alone(root, &quote(path))).flatten();
            alone.unwrap_or(found.command)
        }
        Kind::Other(_) => found.command,
    })
}

/// A path as every shell and every runner reads it.
fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The folder of the project (from the root, empty for the root itself) from
/// which the tool of a language runs the tests of a file. None when the
/// project does not test this language.
fn folder_of_tests<'a>(root: &Path, rel: &'a Path, kind: Kind) -> Option<&'a Path> {
    let tests = |dir: &Path| {
        let found = test_radar::suggest(&root.join(dir));
        found.iter().any(|s| s.kind == kind)
    };
    let above = || rel.ancestors().skip(1);
    match kind {
        // A package is tested from its workspace; alone, from its folder.
        Kind::Cargo => {
            let manifest = |dir: &Path| std::fs::read_to_string(root.join(dir).join("Cargo.toml"));
            let whole = |dir: &&Path| {
                manifest(dir).is_ok_and(|text| {
                    let inside = rel.strip_prefix(dir).unwrap_or(rel);
                    text.contains("[workspace]") && !leaves_out(&text, inside)
                })
            };
            let package = |dir: &&Path| manifest(dir).is_ok();
            above().find(whole).or_else(|| above().find(package))
        }
        Kind::Pytest => python::tests_folder(root, rel),
        // The root when it can: its tool knows of its packages.
        Kind::Js if tests(Path::new("")) => Some(Path::new("")),
        // Not from the folder of the tests: they name the scripts from above.
        Kind::Bats => above().find(|dir| {
            let inside =
                |c: std::path::Component| matches!(c.as_os_str().to_str(), Some("test" | "tests"));
            !dir.components().any(inside) && bats::is_tested(&root.join(dir))
        }),
        Kind::Go | Kind::Rythme | Kind::Js | Kind::Other(_) => above().find(|dir| tests(dir)),
    }
}

/// The command of the tests of a folder, with the Python of the environment
/// that the whole project has when the folder has none of its own.
fn with_python_of(root: &Path, folder: &Path, command: String) -> String {
    let own = python::command_in(&root.join(folder), root);
    match command.find(" -m ") {
        Some(at) => format!("{own}{}", &command[at..]),
        None => command,
    }
}

/// The tests of a Rust file: its package, and its module or its target.
fn cargo(root: &Path, rel: &Path, command: &str) -> String {
    let mut out = command.to_owned();
    let Some(place) = rust::place(&root.join(rel), Some(root)) else {
        return out;
    };
    if out.contains("--workspace") {
        out = out.replace("--workspace", &format!("-p {}", quote(&place.package)));
    }
    match place.target {
        Target::Main => {}
        Target::Bin(name) => out.push_str(&format!(" --bin {}", quote(&name))),
        Target::Test(name) => out.push_str(&format!(" --test {}", quote(&name))),
        Target::Example(_) | Target::Bench(_) | Target::Unknown => return out,
    }
    if !place.module.is_empty() {
        let module = format!("{}::", place.module.join("::"));
        out.push_str(&format!(" {}", quote(&module)));
    }
    out
}

/// Runs the tests, for `limit` at most: the run, and whether the limit
/// stopped it. They do not receive the keys of the person: what they print
/// goes to the model. `may` is asked again just before they start, as
/// `start` says.
pub(crate) fn run(
    start: Start,
    root: &Path,
    command: &str,
    may: &dyn Fn() -> bool,
    cancel: &AtomicBool,
    limit: Duration,
) -> (Run, bool) {
    let keys = crate::private_variables().map(|(name, _)| (name, None));
    let within = Within {
        limit: Some(limit),
        env: keys.chain(start.env).collect(),
        through: start.through,
        room: start.room,
        temp: start.temp,
    };
    let (mut run, late) = test_radar::run_within(within, root, command, may, cancel, &mut |_| {});
    shell::read(&mut run);
    (run, late)
}

/// Whether a run proves that its tests pass. One that was cut says nothing of
/// the tests it did not reach; one that ended in error has something that
/// does not build, or a runner that broke.
pub fn passed(run: &Run) -> bool {
    !run.stopped && !run.results.is_empty() && run.count(Outcome::Failed) == 0 && !broke(run)
}

/// Whether a run ended in error by itself. Not when ShellCheck alone could
/// not work: the script and its tests have nothing to do with it.
pub fn broke(run: &Run) -> bool {
    !run.stopped && run.exit != Some(0) && !shell::is_lint_broken(run)
}

/// The tests that changed between two runs of the same command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compare {
    /// Failed before, pass now.
    pub fixed: Vec<String>,
    /// Failed before, fail still.
    pub still: Vec<String>,
    /// Fail now, and did not before.
    pub broke: Vec<String>,
}

/// What changed from `before` to `after`.
pub fn compare(before: &Run, after: &Run) -> Compare {
    let was: BTreeMap<String, Outcome> = before
        .results
        .iter()
        .map(|r| (r.key(), r.outcome))
        .collect();
    let mut out = Compare::default();
    for r in &after.results {
        let then = was.get(&r.key()).copied();
        match (then, r.outcome) {
            (Some(Outcome::Failed), Outcome::Passed) => out.fixed.push(r.name.clone()),
            (Some(Outcome::Failed), Outcome::Failed) => out.still.push(r.name.clone()),
            (_, Outcome::Failed) => out.broke.push(r.name.clone()),
            _ => {}
        }
    }
    out
}

/// A list of names, cut.
fn names(list: &[String]) -> String {
    let mut out = list
        .iter()
        .take(MOST)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if list.len() > MOST {
        out.push_str(&format!(" and {} more", list.len() - MOST));
    }
    out
}

/// What the model is told of a run: what passed and failed, what changed
/// since the first run of the same command in this task, and what Test
/// Radar knows of these tests from the runs before (`history`).
pub fn report(run: &Run, first: Option<&Run>, history: &[Run], timed_out: bool) -> String {
    let mut out = String::new();
    if timed_out {
        out.push_str(&format!(
            "Stopped after {} s, the limit: run fewer tests (give the path of a file).\n",
            LIMIT.as_secs()
        ));
    }
    let exit = run
        .exit
        .map_or_else(|| "none".to_owned(), |c| c.to_string());
    if run.results.is_empty() {
        out.push_str(&format!(
            "`{}` ran no test (exit code {exit}): it may not build, or no test matches. The end of its output:\n{}",
            run.command,
            run.tail.trim_end()
        ));
        return out;
    }
    let failed: Vec<_> = run
        .results
        .iter()
        .filter(|r| r.outcome == Outcome::Failed)
        .collect();
    out.push_str(&format!(
        "`{}`: {} passed, {} failed, {} skipped, in {:.1} s.\n",
        run.command,
        run.count(Outcome::Passed),
        failed.len(),
        run.count(Outcome::Skipped),
        run.took_ms as f64 / 1000.0
    ));
    if timed_out {
        out.push_str("The tests it did not reach are not counted: these results do not say that they pass.\n");
    }
    if failed.is_empty() && broke(run) {
        out.push_str(&format!(
            "No test failed, but the command ended in error (exit code {exit}): something does not build, or the runner broke. It is not a success: use run with `{}` to read why.\n",
            test_radar::to_read(&run.command)
        ));
    }
    if shell::is_lint_broken(run) {
        out.push_str(&format!(
            "ShellCheck itself ended in error (exit code {exit}): it says nothing of the script.\n"
        ));
    }
    if !failed.is_empty() {
        out.push_str("Failing:\n");
        for r in failed.iter().take(MOST) {
            out.push_str(&format!("- {}", r.name));
            let message: Vec<&str> = r
                .message
                .lines()
                .map(str::trim_end)
                .filter(|l| !l.trim().is_empty())
                .take(4)
                .collect();
            if !message.is_empty() {
                out.push_str(&format!(": {}", message.join(" | ")));
            }
            out.push('\n');
        }
        if failed.len() > MOST {
            out.push_str(&format!("- and {} more\n", failed.len() - MOST));
        }
    }
    if let Some(first) = first {
        let c = compare(first, run);
        out.push_str(&format!(
            "Before (your first run of these tests in this task): {} failed. Now: {} failed.\n",
            first.count(Outcome::Failed),
            failed.len()
        ));
        if !c.fixed.is_empty() {
            out.push_str(&format!("Fixed: {}.\n", names(&c.fixed)));
        }
        if !c.still.is_empty() {
            out.push_str(&format!("Still failing: {}.\n", names(&c.still)));
        }
        if !c.broke.is_empty() {
            out.push_str(&format!(
                "Failing since your changes: {}. Look at them before you finish.\n",
                names(&c.broke)
            ));
        }
    }
    if shell::is_checked(run) {
        out.push_str("These checks only read the script: they did not run it.\n");
    }
    // Test Radar does not keep the checks.
    if let Some(run) = shell::tests_of(run) {
        out.push_str(&radar(&run, history));
    }
    out.trim_end().to_owned()
}

/// What Test Radar knows of the tests of a run: those unstable, those
/// slow.
fn radar(run: &Run, history: &[Run]) -> String {
    if history.is_empty() {
        return "Test Radar has no earlier run of the tests of this project.\n".into();
    }
    let mut all = history.to_vec();
    all.push(run.clone());
    let stats = test_radar::analyse(&all);
    let ran: std::collections::HashSet<String> = run.results.iter().map(|r| r.key()).collect();
    let mine: Vec<_> = stats.iter().filter(|s| ran.contains(&s.key())).collect();
    let mut out = String::new();
    let unstable: Vec<String> = mine
        .iter()
        .filter(|s| s.flaky)
        .map(|s| format!("{} (failed {} of {} runs)", s.name, s.failures, s.runs))
        .collect();
    if !unstable.is_empty() {
        out.push_str(&format!(
            "Unstable in Test Radar, they pass or fail by chance: {}. A failure of one of them may not come from the code: run it again before you believe it.\n",
            names(&unstable)
        ));
    }
    let mut slow: Vec<_> = mine
        .iter()
        .filter_map(|s| s.median_ms.filter(|ms| *ms >= SLOW_MS).map(|ms| (ms, s)))
        .collect();
    slow.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
    if !slow.is_empty() {
        let list: Vec<String> = slow
            .iter()
            .map(|(ms, s)| format!("{} ({:.1} s)", s.name, *ms as f64 / 1000.0))
            .collect();
        out.push_str(&format!(
            "Slow in Test Radar, their median: {}.\n",
            names(&list)
        ));
    }
    if out.is_empty() {
        out.push_str(&format!(
            "Test Radar knows these tests from {} earlier run(s): none unstable, none slow.\n",
            history.len()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use vyron_understand::test_radar::TestResult;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-proof-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn result(name: &str, outcome: Outcome, ms: Option<u64>) -> TestResult {
        TestResult {
            suite: "shop".into(),
            name: name.into(),
            outcome,
            ms,
            message: if outcome == Outcome::Failed {
                "assertion failed: left 15, right 12\nmore".into()
            } else {
                String::new()
            },
            shots: Vec::new(),
        }
    }

    fn of(command: &str, state: &str, results: Vec<TestResult>) -> Run {
        Run {
            at: 1_797_000_000,
            command: command.into(),
            took_ms: 1200,
            exit: Some(1),
            state: Some(state.into()),
            results,
            ..Run::default()
        }
    }

    #[test]
    fn the_tests_run_are_those_of_the_file() {
        let dir = folder("command");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("crates/shop/src/money")).unwrap();
        std::fs::create_dir_all(dir.join("crates/shop/tests")).unwrap();
        std::fs::write(
            dir.join("crates/shop/Cargo.toml"),
            "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n\n[dependencies]\nname = \"x\"\n",
        )
        .unwrap();
        let c = |p: &str| command(&dir, Some(p)).unwrap();
        assert_eq!(
            c("crates/shop/src/cart.rs"),
            "cargo test -p shop --no-fail-fast cart::"
        );
        assert_eq!(
            c("crates/shop/src/money/mod.rs"),
            "cargo test -p shop --no-fail-fast money::"
        );
        assert_eq!(
            c("crates/shop/src/money/euro.rs"),
            "cargo test -p shop --no-fail-fast money::euro::"
        );
        assert_eq!(
            c("crates/shop/src/lib.rs"),
            "cargo test -p shop --no-fail-fast"
        );
        // A file the manifest makes the root of the library.
        std::fs::create_dir_all(dir.join("crates/cart/src")).unwrap();
        std::fs::write(
            dir.join("crates/cart/Cargo.toml"),
            "[package]\nname = \"cart\"\n\n[lib]\npath = \"src/cart.rs\"\n",
        )
        .unwrap();
        assert_eq!(
            c("crates/cart/src/cart.rs"),
            "cargo test -p cart --no-fail-fast"
        );
        assert_eq!(
            c("crates/cart/src/money.rs"),
            "cargo test -p cart --no-fail-fast money::"
        );
        assert_eq!(
            c("crates/shop/tests/checkout.rs"),
            "cargo test -p shop --no-fail-fast --test checkout"
        );
        assert_eq!(
            command(&dir, None).unwrap(),
            "cargo test --workspace --no-fail-fast"
        );

        let py = folder("python");
        std::fs::write(py.join("pytest.ini"), "[pytest]\n").unwrap();
        std::fs::create_dir_all(py.join("tests")).unwrap();
        std::fs::write(py.join("tests/test_cart.py"), "").unwrap();
        let c = command(&py, Some("tests/test_cart.py")).unwrap();
        assert!(
            c.ends_with("-m pytest -v --durations=0 tests/test_cart.py"),
            "{c}"
        );
        let c = command(&py, Some("shop/cart.py")).unwrap();
        assert!(c.ends_with("-m pytest -v --durations=0 -k cart"), "{c}");

        let ry = folder("rythme");
        std::fs::write(ry.join("rythme.toml"), "name = \"shop\"\n").unwrap();
        std::fs::create_dir_all(ry.join("tests")).unwrap();
        std::fs::write(
            ry.join("tests/cart_test.ry"),
            "test \"empty\" = assert(true)\n",
        )
        .unwrap();
        std::fs::write(ry.join("tests/helpers.ry"), "fn cart() = []\n").unwrap();
        let c = |p: &str| command(&ry, Some(p)).unwrap();
        assert_eq!(c("tests/cart_test.ry"), "rythme test tests/cart_test.ry");
        assert_eq!(c("tests"), "rythme test tests");
        // No test in it: those that use it are elsewhere.
        assert_eq!(c("tests/helpers.ry"), "rythme test");
        assert_eq!(c("src/cart.ry"), "rythme test");

        let go = folder("go");
        std::fs::write(go.join("go.mod"), "module shop\n").unwrap();
        assert_eq!(
            command(&go, Some("cart/cart.go")).unwrap(),
            "go test -v ./cart"
        );
        assert_eq!(command(&go, Some("main.go")).unwrap(), "go test -v .");

        // Several languages in one project: each file has its own runner.
        std::fs::create_dir_all(go.join("services/stock/count")).unwrap();
        std::fs::write(go.join("services/stock/go.mod"), "module stock\n").unwrap();
        std::fs::write(go.join("pytest.ini"), "[pytest]\n").unwrap();
        std::fs::write(go.join("Cargo.toml"), "[package]\nname = \"shop\"\n").unwrap();
        let c = |p: &str| command(&go, Some(p)).unwrap();
        assert_eq!(c("cart/cart.go"), "go test -v ./cart");
        assert_eq!(
            c("services/stock/count/count.go"),
            "cd services/stock && go test -v ./count"
        );
        assert_eq!(
            c("services/stock/main.go"),
            "cd services/stock && go test -v ."
        );
        assert!(c("scripts/report.py").ends_with(" --durations=0 -k report"));
        assert!(c("shop/__init__.py").ends_with(" --durations=0 -k shop"));
        assert!(c("tests/conftest.py").ends_with(" --durations=0 tests"));
        assert!(c("conftest.py").ends_with(" --durations=0"));
        assert!(c("src/cart.rs").starts_with("cargo test"));

        let js = folder("js");
        std::fs::write(
            js.join("package.json"),
            "{\"devDependencies\":{\"vitest\":\"3\"}}",
        )
        .unwrap();
        let c = command(&js, Some("src/cart.test.ts")).unwrap();
        assert!(c.ends_with(" cart"), "{c}");

        // No runner: nothing to run.
        let none = folder("none");
        assert_eq!(command(&none, Some("a.txt")), None);
        for d in [dir, py, go, js, none] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_file_is_tested_from_the_folder_of_its_own_project() {
        let top = folder("folders");
        let write = |file: &str, text: &str| {
            let file = top.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        write(
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\nexclude = [\n  \"vendor\",\n]\n",
        );
        write("crates/shop/Cargo.toml", "[package]\nname = \"shop\"\n");
        write("vendor/tls/Cargo.toml", "[package]\nname = \"tls\"\n");
        write(
            "extensions/Cargo.toml",
            "[workspace]\nmembers = [\"case\"]\n",
        );
        write("extensions/case/Cargo.toml", "[package]\nname = \"case\"\n");
        write("site/app.ry", "app(\"Shop\")\n");
        write("site/tests/site_test.ry", "test \"home\" = assert(true)\n");
        write("tool/rythme.toml", "name = \"tool\"\n");
        write("tool/tests/tool_test.ry", "test \"a\" = assert(true)\n");
        let cases =
            "import unittest\nclass Report(unittest.TestCase):\n    def test_a(self): pass\n";
        write("scripts/report.py", "");
        write("scripts/tests/test_report.py", cases);
        write("stock/pyproject.toml", "[tool.pytest.ini_options]\n");
        write("stock/tests/test_count.py", "def test_a(): pass\n");
        write(
            "web/package.json",
            "{\"devDependencies\":{\"vitest\":\"3\"}}",
        );
        let c = |p: &str| command(&top, Some(p));
        let is = |p: &str, wanted: &str| assert_eq!(c(p).as_deref(), Some(wanted), "{p}");
        is(
            "crates/shop/src/cart.rs",
            "cargo test -p shop --no-fail-fast cart::",
        );
        is(
            "vendor/tls/src/cart.rs",
            "cd vendor/tls && cargo test --no-fail-fast cart::",
        );
        is(
            "extensions/case/src/snake.rs",
            "cd extensions && cargo test -p case --no-fail-fast snake::",
        );
        is("site/app.ry", "cd site && facile test");
        is("site/tests/site_test.ry", "cd site && facile test");
        is(
            "tool/tests/tool_test.ry",
            "cd tool && rythme test tests/tool_test.ry",
        );
        let own = python::COMMAND;
        let ends = |p: &str, start: &str, end: &str| {
            let c = c(p).unwrap();
            assert!(c.starts_with(start) && c.ends_with(end), "{p}: {c}");
        };
        ends(
            "scripts/report.py",
            "cd scripts && ",
            " -m unittest discover -v -s tests",
        );
        ends(
            "scripts/tests/test_report.py",
            "cd scripts && ",
            " -m unittest discover -v -s tests -p test_report.py",
        );
        ends(
            "stock/tests/test_count.py",
            "cd stock && ",
            " -m pytest -v --durations=0 tests/test_count.py",
        );
        assert!(
            c("web/src/cart.ts")
                .unwrap()
                .starts_with("cd web && npx vitest")
        );
        // The environment of the whole project serves its folders.
        let python = python::python_in(Path::new(".venv"));
        write(&python.to_string_lossy(), "");
        let up = Path::new("..").join(&python).to_string_lossy().into_owned();
        ends(
            "scripts/report.py",
            &format!("cd scripts && {up} -m "),
            " tests",
        );
        assert_ne!(up, own);
        // A language that nothing tests: not the runner of another one.
        assert_eq!(c("lone/count.go"), None);
        assert_eq!(c("lone/count.ry"), None);
        // What is of no language: the tests of the project.
        is("notes.txt", "cargo test --workspace --no-fail-fast");
        let _ = std::fs::remove_dir_all(top);
    }

    /// A package without tests, in a project whose tests are above it.
    /// Those of any language run, with its own tool or not at all.
    #[test]
    fn every_language_is_tested_by_its_own_tool() {
        let dir = folder("languages");
        let write = |file: &str, text: &str| {
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        write("Cargo.toml", "[package]\nname = \"shop\"\n");
        write("till/pom.xml", "<project/>");
        write("till/src/test/java/shop/TillTest.java", "");
        write("web/composer.json", "{}");
        write("web/phpunit.xml", "<phpunit/>");
        let of = |path: &str| command(&dir, Some(path));
        assert_eq!(
            of("till/src/main/java/shop/Till.java").as_deref(),
            Some("cd till && mvn test -fae")
        );
        let php = of("web/src/Cart.php").unwrap();
        assert!(php.starts_with("cd web && php vendor/bin/phpunit"), "{php}");
        // Never those of Rust, which would prove nothing of it.
        assert_eq!(of("tool/main.swift"), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_python_package_without_tests_is_tested_from_above() {
        let top = folder("above");
        let write = |file: &str, text: &str| {
            let file = top.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        write("pyproject.toml", "[tool.pytest.ini_options]\n");
        write("tests/test_cart.py", "def test_a(): pass\n");
        write("packages/a/pyproject.toml", "[project]\nname = \"a\"\n");
        write("packages/a/shop_a/cart.py", "");
        write("packages/b/pyproject.toml", "[project]\nname = \"b\"\n");
        write("packages/b/tests/unit/test_b.py", "def test_b(): pass\n");
        write("packages/b/shop_b/till.py", "");
        let c = |p: &str| command(&top, Some(p)).unwrap();
        let above = c("packages/a/shop_a/cart.py");
        assert!(!above.contains("cd ") && above.ends_with(" -k cart"));
        assert!(c("packages/b/shop_b/till.py").starts_with("cd packages/b && "));
        let _ = std::fs::remove_dir_all(top);
    }

    /// The name of a folder is a name, not a command.
    #[cfg(unix)]
    #[test]
    fn the_name_of_a_folder_runs_nothing() {
        let top = folder("names");
        for name in [
            "svc$(touch PWNED)",
            "a`touch PWNED`'b",
            "q\"; touch PWNED; \"",
        ] {
            let tests = top.join(name).join("tests");
            std::fs::create_dir_all(&tests).unwrap();
            std::fs::write(
                top.join(name).join("Cargo.toml"),
                "[package]\nname = \"a\"\n",
            )
            .unwrap();
            let command = command(&top, Some(&format!("{name}/tests/buy.rs"))).unwrap();
            // Its folder is reached, and nothing else runs.
            let (folder, _) = command.split_once(" && cargo").unwrap();
            let mut shell = vyron_core::process::shell(&format!("{folder} && pwd"), &top).unwrap();
            let out = shell.output().unwrap();
            let there = String::from_utf8_lossy(&out.stdout);
            assert!(there.trim_end().ends_with(name), "{command}: {there}");
            assert!(!top.join("PWNED").exists() && !top.join(name).join("PWNED").exists());
        }
        // Nor that of a folder above it, which holds the environment.
        let python = python::python_in(Path::new("e$(touch PWNED)/.venv"));
        std::fs::create_dir_all(top.join(python.parent().unwrap())).unwrap();
        std::fs::write(top.join(&python), "").unwrap();
        let inner = top.join("e$(touch PWNED)/stock");
        std::fs::create_dir_all(inner.join("tests")).unwrap();
        std::fs::write(inner.join("pytest.ini"), "[pytest]\n").unwrap();
        let command = command(&top, Some("e$(touch PWNED)/stock/cart.py")).unwrap();
        let mut shell = vyron_core::process::shell(&command, &top).unwrap();
        let _ = shell.output().unwrap();
        assert!(
            !top.join("PWNED").exists() && !inner.join("PWNED").exists(),
            "{command}"
        );
        let _ = std::fs::remove_dir_all(top);
    }

    /// A script is read, never run: only a person says when it may.
    #[cfg(unix)]
    #[test]
    fn a_script_of_a_shell_is_checked_and_never_run() {
        let top = folder("shell");
        std::fs::create_dir_all(top.join("scripts")).unwrap();
        std::fs::write(top.join("Cargo.toml"), "[package]\nname = \"shop\"\n").unwrap();
        let write = |name: &str, text: &str| std::fs::write(top.join(name), text).unwrap();
        write("scripts/deploy.sh", "#!/bin/sh\ntouch RAN\nif true; then\n");
        write("scripts/tidy", "#!/bin/sh\ntouch RAN\n");
        let of = |path: &str| {
            let command = command(&top, Some(path)).unwrap();
            assert!(command.starts_with("sh -n "), "{path}: {command}");
            let never = AtomicBool::new(false);
            let (run, _) = run(Start::default(), &top, &command, &|| true, &never, LIMIT);
            assert!(!top.join("RAN").exists(), "{command}");
            run
        };
        let before = of("scripts/deploy.sh");
        assert_eq!(before.count(Outcome::Failed), 1, "{before:?}");
        let said = report(&before, None, &[], false);
        assert!(
            said.contains("Failing:\n- sh -n scripts/deploy.sh: "),
            "{said}"
        );
        write("scripts/deploy.sh", "#!/bin/sh\ntouch RAN\n");
        let after = of("scripts/deploy.sh");
        assert_eq!(after.count(Outcome::Failed), 0, "{after:?}");
        assert!(after.count(Outcome::Passed) > 0);
        let said = report(&after, Some(&before), &[], false);
        assert!(said.contains("Fixed: sh -n scripts/deploy.sh."), "{said}");
        // Known by its first line alone.
        assert_eq!(of("scripts/tidy").count(Outcome::Failed), 0);
        let _ = std::fs::remove_dir_all(top);
    }

    #[test]
    fn the_report_shows_before_and_after_and_what_test_radar_knows() {
        let command = "cargo test cart::";
        let before = of(
            command,
            "a",
            vec![
                result("cart::tests::total", Outcome::Failed, Some(2)),
                result("cart::tests::empty", Outcome::Passed, Some(1)),
                result("cart::tests::discount", Outcome::Failed, Some(3)),
            ],
        );
        let after = of(
            command,
            "b",
            vec![
                result("cart::tests::total", Outcome::Passed, Some(2)),
                result("cart::tests::empty", Outcome::Failed, Some(1)),
                result("cart::tests::discount", Outcome::Failed, Some(3)),
            ],
        );
        let c = compare(&before, &after);
        assert_eq!(c.fixed, ["cart::tests::total"]);
        assert_eq!(c.still, ["cart::tests::discount"]);
        assert_eq!(c.broke, ["cart::tests::empty"]);

        // Test Radar saw `empty` pass and fail on the same code, and
        // `discount` take long.
        let history = vec![
            of(
                command,
                "z",
                vec![
                    result("cart::tests::empty", Outcome::Passed, Some(1)),
                    result("cart::tests::discount", Outcome::Passed, Some(4000)),
                ],
            ),
            of(
                command,
                "z",
                vec![
                    result("cart::tests::empty", Outcome::Failed, Some(1)),
                    result("cart::tests::discount", Outcome::Passed, Some(5000)),
                ],
            ),
        ];
        let first = report(&before, None, &history, false);
        assert!(
            first.starts_with("`cargo test cart::`: 1 passed, 2 failed, 0 skipped, in 1.2 s."),
            "{first}"
        );
        assert!(
            first.contains("- cart::tests::total: assertion failed: left 15, right 12 | more"),
            "{first}"
        );
        assert!(!first.contains("Before"), "{first}");
        let text = report(&after, Some(&before), &history, false);
        assert!(
            text.contains(
                "Before (your first run of these tests in this task): 2 failed. Now: 2 failed."
            ),
            "{text}"
        );
        assert!(text.contains("Fixed: cart::tests::total."), "{text}");
        assert!(
            text.contains("Still failing: cart::tests::discount."),
            "{text}"
        );
        assert!(
            text.contains("Failing since your changes: cart::tests::empty."),
            "{text}"
        );
        assert!(
            text.contains(
                "Unstable in Test Radar, they pass or fail by chance: cart::tests::empty"
            ),
            "{text}"
        );
        assert!(
            text.contains("Slow in Test Radar, their median: cart::tests::discount ("),
            "{text}"
        );
        // Nothing known: said so.
        assert!(report(&after, None, &[], false).contains("Test Radar has no earlier run"));
        // No test found: the end of the output.
        let mut broken = of(command, "c", vec![]);
        broken.tail = "error[E0425]: cannot find value `x`".into();
        let text = report(&broken, None, &[], true);
        assert!(text.starts_with("Stopped after 300 s"), "{text}");
        assert!(text.contains("ran no test (exit code 1)"), "{text}");
        assert!(text.ends_with("cannot find value `x`"), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn a_run_reads_the_tests_and_stops_at_the_limit() {
        let dir = folder("run");
        let cancel = AtomicBool::new(false);
        let (run, late) = run(
            Start::default(),
            &dir,
            "printf 'test a::b ... ok\\ntest a::c ... FAILED\\n'",
            &|| true,
            &cancel,
            LIMIT,
        );
        assert!(!late);
        assert_eq!(run.count(Outcome::Passed), 1);
        assert_eq!(run.count(Outcome::Failed), 1);
        let start = std::time::Instant::now();
        let (run, late) = run_slow(&dir, &cancel);
        assert!(late, "{run:?}");
        assert!(start.elapsed() < Duration::from_secs(5));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The folder is left, or refused, once the agent was told yes: the state
    /// of the code is read before the tests start, and that takes a moment.
    #[test]
    fn tests_do_not_start_once_the_permission_is_taken_back() {
        let dir = folder("taken-back");
        let never = AtomicBool::new(false);
        let start = Start::default();
        let (run, late) = run(start, &dir, "echo ran> left.txt", &|| false, &never, LIMIT);
        assert!(!dir.join("left.txt").exists());
        assert!(!late && !passed(&run) && run.exit.is_none(), "{run:?}");
        let said = report(&run, None, &[], late);
        assert!(said.contains("Nothing was run"), "{said}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The first tests passed; the limit came before the others.
    #[test]
    fn tests_cut_by_the_limit_have_not_passed() {
        let dir = folder("cut");
        let then = if cfg!(windows) {
            "& ping -n 60 127.0.0.1"
        } else {
            "; sleep 60"
        };
        let command = format!("echo test cart::total ... ok{then}");
        // Longer for a computer so slow that nothing was written yet.
        let cut = [1, 5, 25].into_iter().map(|limit| {
            let limit = Duration::from_secs(limit);
            run(
                Start::default(),
                &dir,
                &command,
                &|| true,
                &AtomicBool::new(false),
                limit,
            )
        });
        let (run, late) = cut
            .into_iter()
            .find(|(run, _)| !run.results.is_empty())
            .unwrap();
        assert!(late, "{run:?}");
        assert_eq!(run.count(Outcome::Passed), 1);
        assert!(!passed(&run), "{run:?}");
        let said = report(&run, None, &[], late);
        assert!(said.starts_with("Stopped after 300 s, the limit"), "{said}");
        assert!(said.contains("do not say that they pass"), "{said}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Only ShellCheck, which runs last, may end in an error that is none of
    /// the script nor of its tests.
    #[test]
    fn the_end_of_a_run_counts_as_its_results_do() {
        let of = |exit, stopped, name: &str| {
            passed(&Run {
                command: name.to_owned(),
                exit,
                stopped,
                results: vec![result(name, Outcome::Passed, None)],
                ..Run::default()
            })
        };
        assert!(of(Some(0), false, "cart::total"));
        assert!(!of(Some(101), false, "cart::total"));
        // Ended by a signal.
        assert!(!of(None, false, "cart::total"));
        assert!(!of(None, true, "cart::total"));
        assert!(!of(Some(101), false, "bash -n cart.sh && cargo test"));
        let lint = "bash -n cart.sh && (bats --timing -r tests; shellcheck -S warning cart.sh)";
        let lint = lint.replace("; ", if cfg!(windows) { " & " } else { "; " });
        assert!(of(Some(2), false, &lint));
        // What it found was not read, or it was killed.
        assert!(!of(Some(1), false, &lint));
        assert!(!of(None, false, &lint));
        assert!(!of(None, true, "bash -n cart.sh"));
        assert!(!passed(&Run {
            exit: Some(0),
            ..Run::default()
        }));
    }

    /// The command of the tests writes in a file that only they know: what
    /// the model is told to run instead can be run.
    #[test]
    fn a_run_that_ended_in_error_tells_a_command_that_can_be_run() {
        for (command, told) in [
            (
                "npx jest --json --outputFile={json} \"src/a b.test.js\"",
                "use run with `npx jest \"src/a b.test.js\"` to read why",
            ),
            (
                "npx vitest run --reporter=json --outputFile={json}",
                "use run with `npx vitest run` to read why",
            ),
            ("cargo test", "use run with `cargo test` to read why"),
        ] {
            let run = of(command, "a", vec![result("total", Outcome::Passed, None)]);
            let said = report(&run, None, &[], false);
            assert!(said.contains(told), "{said}");
        }
    }

    #[cfg(unix)]
    fn run_slow(dir: &Path, cancel: &AtomicBool) -> (Run, bool) {
        run(
            Start::default(),
            dir,
            "sleep 20",
            &|| true,
            cancel,
            Duration::from_millis(300),
        )
    }
}
