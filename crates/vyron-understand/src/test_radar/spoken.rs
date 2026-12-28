//! What the tools of tests write as they run, for those that say the name of
//! each test there: XCTest and Swift Testing, Minitest and Rails, ExUnit, Zig,
//! and any tool that writes in the Test Anything Protocol (TAP).

use super::{Outcome, TestResult, keep};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Reads what one of these tools writes.
#[derive(Debug)]
pub(super) enum Reader {
    Swift(Swift),
    Minitest(Option<usize>),
    ExUnit(ExUnit),
    Zig(Option<usize>),
    Tap(Tap),
}

static SWIFT_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"\bswift(?:\.exe)?\s+test\b"));
static MINITEST_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"\b(?:rake|rails|ruby)(?:\.\w+)?\s[^;&|]*\btest"));
static MIX_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"\bmix(?:\.\w+)?\s+test\b"));
static ZIG_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"\bzig(?:\.exe)?\s+(?:build\s+)?test\b"));
// The tools whose lines are read elsewhere: what their tests print is theirs.
static OTHERS: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(concat!(
        r"\b(?:cargo|go|rythme|facile)(?:\.exe)?\s+(?:\+\S+\s+)?(?:test|t)\b",
        r"|\bbats\s|\bpytest\b|\bunittest\b"
    ))
});

/// Whether what `command` writes is read by [`super::Reader`] itself.
pub(super) fn is_read_elsewhere(command: &str) -> bool {
    OTHERS.is_match(command) && !command.contains("nextest")
}

/// Whether what `command` writes on its two outputs is read together: XCTest
/// names a test on one, and why it failed may be on the other.
pub(super) fn mixes_outputs(command: &str) -> bool {
    SWIFT_COMMAND.is_match(command)
}

impl Reader {
    /// The reader of a command, when it runs one of these tools; `folder` is
    /// where it runs.
    pub fn of(command: &str, folder: &Path) -> Option<Reader> {
        Some(if SWIFT_COMMAND.is_match(command) {
            Reader::Swift(Swift::default())
        } else if MIX_COMMAND.is_match(command) {
            Reader::ExUnit(ExUnit {
                folder: folder.to_path_buf(),
                ..ExUnit::default()
            })
        } else if ZIG_COMMAND.is_match(command) {
            Reader::Zig(None)
        } else if MINITEST_COMMAND.is_match(command) {
            Reader::Minitest(None)
        } else {
            return None;
        })
    }

    /// One for what starts with this line, when it is TAP.
    pub fn starting(line: &str) -> Option<Reader> {
        let tap = line.starts_with("TAP version ") || crate::bats::is_plan(line);
        tap.then(|| Reader::Tap(Tap::default()))
    }

    /// Reads a line.
    pub fn line(&mut self, line: &str, results: &mut Vec<TestResult>) {
        match self {
            Reader::Swift(swift) => swift.line(line, results),
            Reader::Minitest(failed) => minitest(failed, line, results),
            Reader::ExUnit(unit) => unit.line(line, results),
            Reader::Zig(failed) => zig(failed, line, results),
            Reader::Tap(tap) => tap.line(line, results),
        }
    }

    /// What was said where the results of a report do not tell it.
    pub fn finish(self, results: &mut [TestResult]) {
        if let Reader::Swift(swift) = self {
            swift.finish(results);
        }
    }
}

fn result(suite: &str, name: &str, outcome: Outcome, ms: Option<u64>) -> TestResult {
    TestResult {
        suite: suite.to_owned(),
        name: name.to_owned(),
        outcome,
        ms,
        message: String::new(),
        shots: Vec::new(),
    }
}

fn thousand(seconds: &str) -> Option<u64> {
    let seconds: f64 = seconds.parse().ok()?;
    Some((seconds * 1000.0).round() as u64)
}

// `Test Case 'CartTests.testAdds' passed (0.001 seconds)`; on macOS,
// `Test Case '-[ShopTests.CartTests testAdds]' passed (0.001 seconds).`
static XCTEST: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"^Test Case '(?:-\[)?([\w.]+)[. ](\w+)\]?' (started|passed|failed|skipped)(?:.*?\(([\d.]+) seconds\))?",
    )
});
// `✘ Test adds() recorded an issue at CartTests.swift:14:27: Expectation …`.
// The mark is drawn otherwise on macOS and on Windows.
static SWIFT_ISSUE: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"^\S+\s+Test (.+?) recorded an issue(?: with .+?)? at (\S+:\d+:\d+): (.*)$",
    )
});

/// What `swift test` writes: XCTest tells its tests there; Swift Testing tells
/// them in a report, but where they failed, only there.
#[derive(Debug, Default)]
pub(super) struct Swift {
    /// The test of XCTest that runs, and what it says.
    said: Option<String>,
    issues: Vec<(String, String)>,
}

impl Swift {
    fn line(&mut self, line: &str, results: &mut Vec<TestResult>) {
        if let Some(c) = XCTEST.captures(line) {
            if &c[3] == "started" {
                self.said = Some(String::new());
                return;
            }
            let outcome = match &c[3] {
                "passed" => Outcome::Passed,
                "failed" => Outcome::Failed,
                _ => Outcome::Skipped,
            };
            // The module is said on macOS alone: a test is the same on both.
            let suite = c[1].rsplit('.').next().unwrap_or(&c[1]);
            let ms = c.get(4).and_then(|s| thousand(s.as_str()));
            let mut found = result(suite, &c[2], outcome, ms);
            let said = self.said.take().unwrap_or_default();
            if outcome == Outcome::Failed {
                found.message = said;
            }
            results.push(found);
        } else if let Some(c) = SWIFT_ISSUE.captures(line) {
            let name = c[1].trim_matches('"').to_owned();
            self.issues.push((name, format!("{}: {}", &c[2], &c[3])));
        } else if let Some(said) = &mut self.said {
            keep(said, line);
        }
    }

    fn finish(self, results: &mut [TestResult]) {
        for (name, said) in self.issues {
            let why = said.split_once(": ").map_or(&*said, |(_, why)| why);
            let of = |r: &&mut TestResult| {
                r.outcome == Outcome::Failed && r.name == name && r.message.contains(why)
            };
            if let Some(r) = results.iter_mut().find(of) {
                r.message = format!("{said}\n{}", r.message);
            }
        }
    }
}

// `TestCart#test_adds = 0.00 s = .`
static MINITEST: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(\S+)#(.+) = ([\d.]+) s = ([.FES])$"));
// `  1) Failure:`, and `Failure:` alone in Rails: the test is on the next line.
static MINITEST_WHY: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^\s*(?:\d+\) )?(?:Failure|Error|Skipped):$"));
static MINITEST_NAME: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(\S+)#(.+?)(?: \[(.+:\d+)\])?:$"));

/// What `rake test` or `rails test` writes with `-v`.
fn minitest(failed: &mut Option<usize>, line: &str, results: &mut Vec<TestResult>) {
    if let Some(c) = MINITEST.captures(line) {
        let outcome = match &c[4] {
            "." => Outcome::Passed,
            "S" => Outcome::Skipped,
            _ => Outcome::Failed,
        };
        results.push(result(&c[1], &c[2], outcome, thousand(&c[3])));
        *failed = None;
    } else if MINITEST_WHY.is_match(line) || line.trim().is_empty() {
        *failed = None;
    } else if let Some(c) = MINITEST_NAME.captures(line) {
        let of = |r: &TestResult| r.outcome == Outcome::Failed && r.suite == c[1] && r.name == c[2];
        *failed = results.iter().rposition(of);
        if let (Some(i), Some(place)) = (*failed, c.get(3)) {
            keep(&mut results[i].message, place.as_str());
        }
    } else if let Some(i) = *failed {
        keep(&mut results[i].message, line);
    }
}

// `ShopTest [test/shop_test.exs]`
static EXUNIT_SUITE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(\S+) \[(\S+\.exs?)\]$"));
// `  * test adds [L#4]  * test adds (0.1ms) [L#4]`: the line is written over.
static EXUNIT: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"^.*\* (.+) \((?:([\d.]+)ms|(skipped|excluded|invalid))\)(?: \[L#\d+\])?$",
    )
});
// `  1) test cart breaks (ShopTest)`
static EXUNIT_WHY: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^\s+\d+\) (.+) \((\S+)\)$"));

/// What `mix test --trace` writes.
#[derive(Debug, Default)]
pub(super) struct ExUnit {
    folder: PathBuf,
    /// The application of an umbrella it runs in: its paths start there.
    inside: String,
    suite: String,
    /// The file of each module.
    modules: Vec<(String, String)>,
    failed: Option<usize>,
}

impl ExUnit {
    fn line(&mut self, line: &str, results: &mut Vec<TestResult>) {
        if let Some(name) = line.strip_prefix("==> ") {
            let inside = format!("apps/{name}/");
            let there = self.folder.join(&inside).is_dir();
            self.inside = if there { inside } else { String::new() };
            self.failed = None;
        } else if let Some(c) = EXUNIT_SUITE.captures(line) {
            self.suite = format!("{}{}", self.inside, &c[2]);
            self.modules.push((c[1].to_owned(), self.suite.clone()));
            self.failed = None;
        } else if let Some(c) = EXUNIT.captures(line) {
            self.failed = None;
            let outcome = match c.get(3).map(|m| m.as_str()) {
                None => Outcome::Passed,
                Some("skipped") => Outcome::Skipped,
                Some("invalid") => Outcome::Failed,
                // Not asked for.
                Some(_) => return,
            };
            let ms = c.get(2).and_then(|ms| ms.as_str().parse::<f64>().ok());
            let ms = ms.map(|ms| ms.round() as u64);
            results.push(result(&self.suite, &c[1], outcome, ms));
        } else if let Some(c) = EXUNIT_WHY.captures(line) {
            let file = self.modules.iter().rev().find(|(name, _)| *name == c[2]);
            let of =
                |r: &TestResult| r.name == c[1] && file.is_none_or(|(_, file)| r.suite == *file);
            self.failed = results.iter().rposition(of);
            if let Some(i) = self.failed {
                results[i].outcome = Outcome::Failed;
            }
        } else if line.starts_with("Finished in ") {
            self.failed = None;
        } else if let Some(i) = self.failed {
            let line = line.strip_prefix("     ").unwrap_or(line);
            // Its places start in the application too.
            let place = !self.inside.is_empty() && line.trim_start().starts_with("test/");
            match place {
                true => keep(
                    &mut results[i].message,
                    &line.replacen("test/", &format!("{}test/", self.inside), 1),
                ),
                false => keep(&mut results[i].message, line),
            }
        }
    }
}

// `error: 'root.test.adds' failed:`, and without a reason in older ones.
static ZIG: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^error: '(.+?)\.?test\.(.+)' failed(?::.*)?$"));
// `Build Summary: 5/5 steps succeeded; 5/5 tests passed`
static ZIG_ALL: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^Build Summary: .*?(\d+)/(\d+) tests passed"));

/// What `zig build test` writes: it names those that failed alone, so all the
/// others are one line, that of the step.
fn zig(failed: &mut Option<usize>, line: &str, results: &mut Vec<TestResult>) {
    if let Some(c) = ZIG.captures(line) {
        results.push(result(&c[1], &c[2], Outcome::Failed, None));
        *failed = Some(results.len() - 1);
    } else if let Some(c) = ZIG_ALL.captures(line) {
        *failed = None;
        if results.is_empty() && &c[1] != "0" {
            results.push(result("build.zig", "test", Outcome::Passed, None));
        }
    } else if line.starts_with("failed command: ") {
        *failed = None;
    } else if let Some(i) = *failed {
        keep(
            &mut results[i].message,
            line.strip_prefix("       ").unwrap_or(line),
        );
    }
}

// `not ok 2 - breaks # TODO later`
static TAP: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"^(\s*)(not )?ok\b(?:\s+\d+)?\s*(?:-\s+)?(.*?)(?:\s+#\s*(?i:(skip|todo))\b.*)?$",
    )
});
static TAP_INSIDE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(\s*)# Subtest: (.*)$"));
static TAP_TIME: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^\s*duration_ms: ([\d.]+)$"));

/// What a tool that knows the Test Anything Protocol writes.
#[derive(Debug, Default)]
pub(super) struct Tap {
    /// The tests that hold the next ones: how far their line starts, their
    /// name, and whether they held one.
    around: Vec<(usize, String, bool)>,
    /// The last test told: what comes next is about it.
    last: Option<usize>,
}

impl Tap {
    fn line(&mut self, line: &str, results: &mut Vec<TestResult>) {
        if let Some(c) = TAP_INSIDE.captures(line) {
            self.last = None;
            self.around.push((c[1].len(), c[2].to_owned(), false));
            return;
        }
        if let Some(c) = TAP.captures(line) {
            self.last = None;
            let far = c[1].len();
            let mut held = false;
            while self.around.last().is_some_and(|(at, ..)| *at >= far) {
                held |= self
                    .around
                    .pop()
                    .is_some_and(|(at, _, held)| at == far && held);
            }
            // It says how those inside ended: they are told already.
            if held {
                return;
            }
            for (.., held) in &mut self.around {
                *held = true;
            }
            let outcome = match (c.get(2), c.get(4)) {
                // One to do may fail.
                (_, Some(_)) => Outcome::Skipped,
                (Some(_), None) => Outcome::Failed,
                (None, None) => Outcome::Passed,
            };
            let mut name = String::new();
            for (_, group, _) in &self.around {
                name = format!("{name}{group} ");
            }
            name += &c[3];
            if name.trim().is_empty() {
                name = (results.len() + 1).to_string();
            }
            results.push(result("", name.trim(), outcome, None));
            self.last = Some(results.len() - 1);
            return;
        }
        let Some(r) = self.last.map(|i| &mut results[i]) else {
            return;
        };
        if let Some(c) = TAP_TIME.captures(line) {
            r.ms = c[1].parse::<f64>().ok().map(|ms| ms.round() as u64);
        } else if r.outcome == Outcome::Failed
            && !matches!(line.trim(), "---" | "...")
            && !crate::bats::is_plan(line.trim())
        {
            keep(&mut r.message, line.trim_start().trim_start_matches("# "));
        }
    }
}
