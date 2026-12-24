//! The proof of a fix: the agent runs the tests about what it changes,
//! before and after, and reads what Test Radar knows of them.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use vyron_understand::test_radar::{self, Kind, Outcome, Run};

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
    let mut all = test_radar::suggest(root);
    let Some(path) = path
        .map(|p| p.trim().trim_start_matches("./"))
        .filter(|p| !p.is_empty() && *p != ".")
    else {
        return all.into_iter().next().map(|s| s.command);
    };
    let rel = Path::new(path);
    let runner = runner_of(rel);
    if runner == Some(Kind::Go)
        && let Some(command) = go_module(root, rel)
    {
        return Some(command);
    }
    let own = all.iter().position(|s| Some(s.kind) == runner);
    if all.is_empty() {
        return None;
    }
    let found = all.swap_remove(own.unwrap_or(0));
    let stem = rel.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    Some(match found.kind {
        Kind::Cargo => cargo(root, rel, &found.command),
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
    })
}

/// A path as every shell and every runner reads it.
fn slashed(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The tests of a Go file whose module is in a folder of the project (a
/// service, a tool): `go` runs from there. None when it is at the root, or
/// when there is none.
fn go_module(root: &Path, rel: &Path) -> Option<String> {
    let folder = rel.parent()?;
    let module = folder
        .ancestors()
        .find(|d| root.join(d).join("go.mod").is_file())
        .filter(|d| *d != Path::new(""))?;
    let package = match folder.strip_prefix(module).map(slashed) {
        Ok(inside) if !inside.is_empty() => format!("./{inside}"),
        _ => ".".to_owned(),
    };
    Some(format!(
        "cd {} && go test -v {}",
        quote(&slashed(module)),
        quote(&package)
    ))
}

/// The tests of a Rust file: its package, and its module or its target.
fn cargo(root: &Path, rel: &Path, command: &str) -> String {
    // The nearest package above the file.
    let mut package: Option<(String, &Path, String)> = None;
    let mut dir = rel.parent();
    while let Some(d) = dir {
        if let Ok(manifest) = std::fs::read_to_string(root.join(d).join("Cargo.toml"))
            && let Some(name) = package_name(&manifest)
        {
            package = Some((name, d, manifest));
            break;
        }
        dir = d.parent();
    }
    let mut out = command.to_owned();
    let inside = match &package {
        Some((name, d, manifest)) => {
            if out.contains("--workspace") {
                out = out.replace("--workspace", &format!("-p {}", quote(name)));
            }
            let inside = rel.strip_prefix(d).unwrap_or(rel);
            // The root of a target the manifest names: every test of it.
            let shown = inside.to_string_lossy().replace('\\', "/");
            if manifest.lines().any(|l| {
                l.split_once('=').is_some_and(|(k, v)| {
                    k.trim() == "path" && v.trim().trim_matches(['"', '\'']) == shown
                })
            }) {
                return out;
            }
            inside
        }
        None => rel,
    };
    let parts: Vec<String> = inside
        .with_extension("")
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    match parts.first().map(String::as_str) {
        Some("tests") if parts.len() == 2 => format!("{out} --test {}", quote(&parts[1])),
        Some("src") => {
            let mut module: Vec<&str> = parts[1..].iter().map(String::as_str).collect();
            if matches!(module.last(), Some(&"mod")) {
                module.pop();
            }
            if module.len() == 1 && matches!(module[0], "lib" | "main") {
                module.clear();
            }
            if module.first() == Some(&"bin") {
                return match module.get(1) {
                    Some(bin) => format!("{out} --bin {}", quote(bin)),
                    None => out,
                };
            }
            if module.is_empty() {
                out
            } else {
                format!("{out} {}", quote(&format!("{}::", module.join("::"))))
            }
        }
        _ => out,
    }
}

/// The name in the `[package]` table of a manifest.
fn package_name(manifest: &str) -> Option<String> {
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "name"
        {
            let name = value.trim().trim_matches('"').trim_matches('\'');
            return (!name.is_empty()).then(|| name.to_owned());
        }
    }
    None
}

/// A word of a command, quoted when it needs to be.
fn quote(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:".contains(c))
    {
        word.to_owned()
    } else {
        format!("\"{}\"", word.replace('"', ""))
    }
}

/// Runs the tests, for `limit` at most: the run, and whether the limit
/// stopped it.
pub fn run(root: &Path, command: &str, cancel: &AtomicBool, limit: Duration) -> (Run, bool) {
    let stop = AtomicBool::new(false);
    let done = AtomicBool::new(false);
    // What the run says while it works is not read here.
    let (events, read) = std::sync::mpsc::channel();
    drop(read);
    std::thread::scope(|scope| {
        let watch = scope.spawn(|| {
            let start = Instant::now();
            while !done.load(Ordering::Relaxed) {
                if cancel.load(Ordering::Relaxed) {
                    stop.store(true, Ordering::Relaxed);
                    return false;
                }
                if start.elapsed() > limit {
                    stop.store(true, Ordering::Relaxed);
                    return true;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            false
        });
        let run = test_radar::run(root, command, &stop, &events);
        done.store(true, Ordering::Relaxed);
        let timed_out = watch.join().unwrap_or(false);
        (run, timed_out)
    })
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
    if run.results.is_empty() {
        let exit = run
            .exit
            .map_or_else(|| "none".to_owned(), |c| c.to_string());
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
    out.push_str(&radar(run, history));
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
        }
    }

    fn of(command: &str, state: &str, results: Vec<TestResult>) -> Run {
        Run {
            at: 1_797_000_000,
            command: command.into(),
            took_ms: 1200,
            exit: Some(1),
            stopped: false,
            state: Some(state.into()),
            results,
            tail: String::new(),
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
            &dir,
            "printf 'test a::b ... ok\\ntest a::c ... FAILED\\n'",
            &cancel,
            LIMIT,
        );
        assert!(!late);
        assert_eq!(run.count(Outcome::Passed), 1);
        assert_eq!(run.count(Outcome::Failed), 1);
        let start = Instant::now();
        let (run, late) = run_slow(&dir, &cancel);
        assert!(late, "{run:?}");
        assert!(start.elapsed() < Duration::from_secs(5));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    fn run_slow(dir: &Path, cancel: &AtomicBool) -> (Run, bool) {
        run(dir, "sleep 20", cancel, Duration::from_millis(300))
    }
}
