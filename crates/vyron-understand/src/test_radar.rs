//! Test Radar: the tests of the project run from VYRON, read as they pass
//! (Cargo, pytest, Go, Jest, Vitest, bats…) or in the report of their tool
//! ([`reports`]), and kept run after run, to see which
//! ones broke, which are slow, and which pass or fail by chance (flaky).

pub(crate) mod again;
pub(crate) mod reports;
mod shots;
mod spoken;
mod tools;
#[cfg(test)]
mod tried;
mod written;

pub use again::{Named, again};
pub use shots::Shots;
pub use written::{Written, around, for_file, kinds_of, written};

use crate::bats;
use crate::covered::ask::{Plan, plan};
use crate::covered::{self, Covered, Lack};
use crate::lines::{self, Line};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant, UNIX_EPOCH};
use vyron_core::process::{self, Ended, Order, Outputs, Room, Step, text_here, written_for};
use vyron_core::python;
use vyron_core::script::quote;
use vyron_filesystem::exclude::Exclude;
use vyron_filesystem::made_of::{self, Source};
use vyron_filesystem::projects::Project;
use vyron_platform_core::TaskId;
use vyron_security::secrets::DOTS;
use vyron_security::veil::Known;

/// How a test ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Outcome {
    /// It passed.
    Passed,
    /// It failed.
    Failed,
    /// It was not run (ignored, skipped).
    Skipped,
}

/// A test in a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestResult {
    /// Where it lives: the test binary, the file, the package.
    pub suite: String,
    /// Its name.
    pub name: String,
    /// How it ended.
    pub outcome: Outcome,
    /// How long it took, when the runner says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
    /// What it said when it failed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
    /// The pictures of when it failed: where they are, then the names VYRON
    /// has for them once it kept them ([`Shots`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shots: Vec<String>,
}

impl TestResult {
    /// What tells it from the others: suite and name.
    pub fn key(&self) -> String {
        format!("{}\u{1f}{}", self.suite, self.name)
    }
}

/// A run of the tests.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// When it started, in seconds since 1970.
    pub at: i64,
    /// The command run.
    pub command: String,
    /// How long it took.
    pub took_ms: u64,
    /// Its exit code, if it ended by itself.
    pub exit: Option<i32>,
    /// Whether it was stopped.
    #[serde(default)]
    pub stopped: bool,
    /// The state of the code: the Git commit and its changes, as a hash.
    #[serde(default)]
    pub state: Option<String>,
    /// The tests.
    pub results: Vec<TestResult>,
    /// The end of the output, when no test was found in it (it did not
    /// build, the command is wrong); or what ShellCheck said after them, and
    /// how many of those of bats did not run.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub tail: String,
    /// The command it is a part of, when it ran some of its tests only: one
    /// alone, or those that had failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of: Option<String>,
    /// Whether the secrets it says are masked: see [`Run::masked`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub masked: bool,
}

impl Run {
    /// The run as it is kept, without the secrets its tests or its command
    /// said: a test that fails often prints the address or the key it used.
    pub fn masked(&self) -> Run {
        let mut run = self.clone();
        if run.masked {
            return run;
        }
        let mut known = Known::default();
        let mut hide = |text: &mut String| {
            if !text.is_empty() {
                *text = known.hide(text, 0..text.len());
            }
        };
        hide(&mut run.command);
        hide(&mut run.tail);
        run.part_of.iter_mut().for_each(&mut hide);
        for result in &mut run.results {
            hide(&mut result.message);
        }
        run.masked = true;
        run
    }

    /// Its command, to run it again, or that it is a part of: none when a
    /// part of it was masked.
    pub fn command_again(&self) -> Option<&str> {
        let command = self.part_of.as_ref().unwrap_or(&self.command);
        let whole = !command.is_empty() && !command.contains(DOTS);
        whole.then_some(command.as_str())
    }

    /// How many tests ended this way.
    pub fn count(&self, outcome: Outcome) -> usize {
        self.results.iter().filter(|r| r.outcome == outcome).count()
    }
}

/// What a project runs its tests with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `cargo test`.
    Cargo,
    /// `pytest`, or the `unittest` that comes with Python.
    Pytest,
    /// `go test`.
    Go,
    /// Jest or Vitest, which write their results as JSON.
    Js,
    /// `rythme test`, or `facile test` for a web application of Facile.
    Rythme,
    /// `bats`, for the scripts of a shell.
    Bats,
    /// The tool of another language: Maven, CTest, PHPUnit…
    Other(Source),
}

/// A way to run the tests of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// What it runs.
    pub kind: Kind,
    /// The command; `{json}` stands for a file the runner writes, and
    /// `{reports}` for a folder of them.
    pub command: String,
}

/// The ways the project runs its tests, the likeliest first: those of its
/// folder alone.
pub fn suggest(root: &Path) -> Vec<Suggestion> {
    let mut found = with_tools(root, root, &made_of::tools(root));
    if let Some(command) = bats::command(root) {
        found.push(Suggestion {
            kind: Kind::Bats,
            command,
        });
    }
    found
}

/// The ways the project runs its tests, then those of the projects inside it
/// that `may` run, from its folder.
pub fn suggest_all(root: &Path, may: &dyn Fn(&Path) -> bool) -> Vec<Suggestion> {
    let mut found = suggest(root);
    for part in made_of::parts(root).into_iter().skip(1) {
        let folder = root.join(&part.folder);
        let inside = with_tools(&folder, root, &part.tools);
        if inside.is_empty() || !may(&folder) {
            continue;
        }
        let place = part.folder.to_string_lossy().replace('\\', "/");
        found.extend(inside.into_iter().map(|s| Suggestion {
            command: format!("cd {} && {}", quote(&place), s.command),
            ..s
        }));
    }
    found
}

/// The ways these tools run the tests of a folder of the project `top`, as
/// [`Reader`] reads them.
fn with_tools(folder: &Path, top: &Path, tools: &[Source]) -> Vec<Suggestion> {
    let text = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap_or_default();
    let mut out = Vec::new();
    for tool in tools {
        let (kind, command) = match tool {
            Source::Cargo if text("Cargo.toml").contains("[workspace]") => {
                (Kind::Cargo, "cargo test --workspace --no-fail-fast".into())
            }
            Source::Cargo => (Kind::Cargo, "cargo test --no-fail-fast".into()),
            Source::Go => (Kind::Go, "go test -v ./...".into()),
            Source::Npm(_) => {
                let package = text("package.json");
                let command = if package.contains("\"vitest\"") {
                    Some("npx vitest run --reporter=json --outputFile={json}".to_owned())
                } else if package.contains("\"jest\"") {
                    Some("npx jest --json --outputFile={json}".to_owned())
                } else {
                    tools::command(*tool, folder)
                };
                let both = command.into_iter().chain(tools::of_pages(folder));
                out.extend(both.map(|command| Suggestion {
                    kind: Kind::Js,
                    command,
                }));
                continue;
            }
            // An application of Facile is tested by it, not by Rythme alone.
            Source::Rythme if tools.contains(&Source::Facile) => continue,
            Source::Rythme => (Kind::Rythme, "rythme test".into()),
            Source::Facile => (Kind::Rythme, "facile test".into()),
            Source::Python if python::is_tested(folder) => {
                let words = match python::tests_of(folder) {
                    (python::Tests::Pytest, _) => "-m pytest -v --durations=0".to_owned(),
                    (python::Tests::Unittest, dir) => {
                        python::unittest_words(folder, dir, None, None).join(" ")
                    }
                };
                let own = python::command_in(folder, top);
                (Kind::Pytest, format!("{own} {words}"))
            }
            _ => match tools::command(*tool, folder) {
                Some(command) => (Kind::Other(*tool), command),
                None => continue,
            },
        };
        out.push(Suggestion { kind, command });
    }
    out
}

static ANSI: LazyLock<Regex> = LazyLock::new(|| crate::pattern::fixed(r"\x1b\[[0-9;?]*[A-Za-z]"));
static CARGO_RUNNING: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"^\s*Running (?:unittests )?(\S+) \((?:.*[/\\])?([A-Za-z0-9_]+?)(?:-[0-9a-f]{8,})?(?:\.exe)?\)",
    )
});
static CARGO_TEST: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^test (\S+)( - .+?)? \.\.\. (ok|FAILED|ignored)"));
// An example of the documentation: `src/lib.rs - cart::add (line 5)`, or
// `src/lib.rs - (line 5)` for that of the file itself.
static CARGO_DOC: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(\S+) - (?:(.+) )?\(line (\d+)\)"));
// `error[E0308]: mismatched types`, whose lines go on until an empty one.
static CARGO_ERROR: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^error(?:\[E\d+\])?: "));
static CARGO_BROKEN: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^error: could not compile `([^`]+)`"));
// `test_a (test_cart.Basket.test_a) ... ok`. Python wrote the class alone
// before its version 3.11; a test that says what it does has it on a line of
// its own, before the result.
static UNITTEST: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(\w+) \(([\w.]+)\)(.*)$"));
static UNITTEST_END: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"(?:^|\.\.\. ?)(ok|FAIL|ERROR|skipped .*|expected failure|unexpected success)$",
    )
});
static UNITTEST_WHY: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(?:FAIL|ERROR): (\w+) \(([\w.]+)\)"));
static UNITTEST_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"\s-m\s+unittest\b([^;&|]*)"));
// The folder a command goes into before it runs the tests.
static ELSEWHERE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r#"^cd (?:"([^"]+)"|'([^']+)'|([^\s"'&]+)) && "#));
static PYTEST: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(r"^(\S+?)::(.+?) (PASSED|FAILED|ERROR|SKIPPED|XFAIL|XPASS)\b")
});
static PYTEST_DURATION: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(r"^(\d+(?:\.\d+)?)s (call|setup|teardown)\s+(\S+?)::(.+?)\s*$")
});
static PYTEST_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(r"^_{3,} (?:ERROR at (?:setup|teardown) of )?(.+?) _{3,}$")
});
// `=== RUN   TestA`: what comes next is said by this test.
static GO_TEST: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^=== (RUN|CONT|NAME|PAUSE)\s+(\S+)$"));
// `FAIL  example.com/shop [build failed]`: none of its tests ran.
static GO_BROKEN: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^FAIL\s+(\S+) \[(?:build|setup) failed\]$"));
// What the compiler says comes after `# example.com/shop`, or
// `# example.com/shop [example.com/shop.test]`; go vet writes
// `# [example.com/shop]`.
static GO_BUILDS: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^# \[?([^\s\[\]]+)\]?(?: \[\S+\])?$"));
static GO_ERROR: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(?:\S+\.(?:go|s|c|h|mod):\d+|\t|too many errors)"));
// The line that ends a package, and those just before it.
static GO_END: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(?:FAIL|PASS|exit status \d+|ok\s.*|FAIL\s.*)$"));
// Where a test failed: the file has no folder.
static GO_PLACE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"(?m)^(\s*)([^\s:/\\]+\.go)(:\d+: )"));
static GO_RESULT: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(r"^\s*--- (PASS|FAIL|SKIP): (\S+) \((\d+(?:\.\d+)?)s\)")
});
static GO_PACKAGE: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"^(?:ok|FAIL|---)?\s*(?:ok|FAIL)?\s+(\S+)\s+(?:\d+(?:\.\d+)?s|\(cached\))",
    )
});
// The program of a command, not a folder of that name: `cd rythme && cargo
// test` is Cargo's. What follows `test` is its last capture.
static RYTHME_COMMAND: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r#"(?:^|[;&|(])\s*(?:\w+=\S*\s+)*(?:\S*[/\\])?(rythme|facile)(?:\.exe)?["']?\s(?:[^;&|]*?\s)?test\b([^;&|]*)"#,
    )
});
static CARGO_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"\bcargo\s+(?:\S+\s+)*?(?:test|t|nextest)\b"));
static GO_COMMAND: LazyLock<Regex> = LazyLock::new(|| crate::pattern::fixed(r"\bgo\s+test\b"));
// A duration has the decimal sign of the language: `1.25 s` or `1,25 s`.
static RYTHME_TEST: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^  ([✓✗]) (.+?)(?: \((\d+(?:[.,]\d+)?) (ms|s)\))?$"));
// `Running 2 of 3 test(s) of tests/a.ry`, in the eight languages of Rythme.
static RYTHME_FILE: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(concat!(
        r"^(?:Running|Exécution de|Ejecutando|Esecuzione di|Executando) \d+ ",
        r"(?:(?:of|de) \d+ )?(?:test\(s\)|prueba\(s\)|teste\(s\)|test)",
        r"(?: (?:sur|su) \d+)? (?:of|de|di) (?<latin>.+\.ry)$",
        r"|^\d+ (?:von \d+ )?Test\(s\) von (?<de>.+\.ry) werden ausgeführt$",
        r"|^正在运行 (?<zh>.+\.ry) 的 \d+ ",
        r"|^(?<ja>.+\.ry) の \d+ ",
    ))
});
static RYTHME_BROKEN: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^✗ (.+?\.ry)(?:\s?: |：)"));
// The files of a command: words that end in `.ry`, quoted or not.
static RYTHME_NAMED: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(r#""([^"]+\.ry)"|'([^']+\.ry)'|([^\s"']+\.ry)(?:\s|$)"#)
});

/// Reads the output of a test command, line after line.
#[derive(Debug, Default)]
pub struct Reader {
    /// The folder the tests run in.
    root: PathBuf,
    /// Whether `rythme test` or `facile test` writes it: other tools draw
    /// the same marks with another meaning.
    rythme: Option<Rythme>,
    /// What Rythme said since its last test: why a file could not run.
    said: String,
    /// The tests found so far.
    pub results: Vec<TestResult>,
    suite: String,
    /// Where the output of a failure goes: its index, and where it ends.
    collecting: Option<(usize, Section)>,
    /// Go tests waiting for the line of their package.
    go_pending: Vec<usize>,
    /// The Go tests that run, with what each said: `go test -v` writes it
    /// before the result.
    go_said: HashMap<String, String>,
    /// The one speaking.
    go_test: Option<String>,
    /// The Go packages that do not build, with what the compiler said.
    go_broken: HashMap<String, String>,
    /// The one it speaks of.
    go_package: Option<String>,
    /// What the compiler of Rust said, for the package it names after.
    cargo_said: String,
    /// Whether it speaks of an error.
    cargo_error: bool,
    /// Where the modules of `python -m unittest` are, when it runs.
    unittest: Option<PathBuf>,
    /// Its test whose result comes on a later line.
    unittest_test: Option<(String, String)>,
    /// What bats writes, when it runs: other tools write the like (TAP).
    bats: Option<bats::Reader>,
    /// What a tool that names each of its tests writes.
    spoken: Option<spoken::Reader>,
    /// Whether the lines are those of a tool read here: a test of theirs may
    /// write what another tool would.
    ours: bool,
    /// Whether a report told the tests.
    told: bool,
    /// The last lines, in case no test is found.
    tail: Vec<String>,
}

/// Which program writes the results of tests written in Rythme.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Rythme {
    /// `rythme test`, which says the file in a sentence.
    Rythme,
    /// `facile test`, which writes the file alone on a line, relative to
    /// one of these folders.
    Facile(Vec<PathBuf>),
}

/// The only `.ry` file with tests of a Rythme project: `rythme test` does
/// not name a file when it tests one only.
fn only_rythme_tests(root: &Path) -> Option<String> {
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for path in entries.flatten().map(|e| e.path()) {
            if out.len() > 1 {
                return;
            }
            if path.is_dir() {
                let hidden = path
                    .file_name()
                    .is_some_and(|n| n.as_encoded_bytes().starts_with(b"."));
                if depth > 0 && !hidden {
                    walk(root, &path, depth - 1, out);
                }
            } else if has_rythme_tests(&path) {
                let shown = path.strip_prefix(root).unwrap_or(&path);
                out.push(shown.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    for folder in ["src", "tests"] {
        walk(root, &root.join(folder), 8, &mut out);
    }
    (out.len() == 1).then(|| out.remove(0))
}

/// Whether a file is written in Rythme and has tests.
pub fn has_rythme_tests(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "ry")
        && std::fs::read_to_string(path)
            .is_ok_and(|text| text.lines().any(|l| l.trim_start().starts_with("test ")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Cargo,
    Pytest,
    /// Whether its header is over: a line of dashes ends it.
    Unittest(bool),
    /// Whether everything goes with the failure until the next result: a
    /// panic, or what an example printed, is not indented.
    Go(bool),
    /// Whether the place of the failure was read: its message may have
    /// empty lines before it.
    Rythme(bool),
}

/// The most of a failure kept.
const MOST_MESSAGE: usize = 16 * 1024;

impl Reader {
    /// A reader for the output of `command`, run in `root`.
    pub fn of(command: &str, root: &Path) -> Reader {
        let mut reader = Reader {
            bats: bats::Reader::of(command, &folder_of(command, root)),
            spoken: spoken::Reader::of(command, &folder_of(command, root)),
            ours: spoken::is_read_elsewhere(command),
            ..Reader::default()
        };
        if let Some(c) = UNITTEST_COMMAND.captures(command) {
            // `-t` names the folder of the packages, else `-s` that of the
            // tests: a module is a file from there.
            let words: Vec<&str> = c[1]
                .split_whitespace()
                .map(|w| w.trim_matches(['"', '\'']))
                .collect();
            let after = |option| {
                let at = words.iter().position(|w| *w == option)?;
                words.get(at + 1).filter(|folder| **folder != ".")
            };
            let folder = match words.contains(&"-t") {
                true => after("-t"),
                false => after("-s"),
            };
            let folder = folder.map_or_else(PathBuf::new, PathBuf::from);
            reader.root = folder_of(command, root);
            reader.unittest = Some(folder);
            return reader;
        }
        let Some(c) = RYTHME_COMMAND.captures(command) else {
            return reader;
        };
        if &c[1] == "facile" {
            // The folder of the application may be given: `facile test site`.
            let given = command.split_whitespace().map(|w| root.join(w));
            let folders = std::iter::once(root.to_path_buf()).chain(given);
            reader.rythme = Some(Rythme::Facile(folders.collect()));
        } else {
            reader.rythme = Some(Rythme::Rythme);
            // The file is only said when there are several: a test keeps
            // its place whether its file runs alone or with the others.
            let mut named = RYTHME_NAMED
                .captures_iter(&c[2])
                .filter_map(|f| f.iter().skip(1).flatten().next())
                .map(|f| f.as_str().trim_start_matches("./").to_owned());
            reader.suite = match (named.next(), named.next()) {
                (Some(file), None) => file,
                // Not after `cd elsewhere && `.
                (None, _) if c.get(0).is_some_and(|m| m.start() == 0) => {
                    only_rythme_tests(root).unwrap_or_default()
                }
                _ => String::new(),
            };
        }
        reader
    }

    /// Whether what `command` writes on its two outputs is read together:
    /// the mark of a test and why it failed, in Rythme, the name of a
    /// package and why it does not build, in Go, or the program of the tests
    /// and the tests themselves, in Rust.
    fn mixes_outputs(command: &str) -> bool {
        RYTHME_COMMAND.is_match(command)
            || CARGO_COMMAND.is_match(command)
            || GO_COMMAND.is_match(command)
            || spoken::mixes_outputs(command)
    }

    /// Whether what `command` writes tells its tests nowhere: neither in its
    /// lines, as far as is known, nor in a file it is given.
    fn needs_reports(command: &str) -> bool {
        !spoken::is_read_elsewhere(command)
            && !reports::names_its_own(command)
            && spoken::Reader::of(command, Path::new("")).is_none()
            && !["{json}", reports::HERE]
                .iter()
                .any(|given| command.contains(given))
    }

    /// The file whose tests come next, when a line says it.
    fn rythme_file(&self, line: &str) -> Option<String> {
        match self.rythme.as_ref()? {
            Rythme::Rythme => RYTHME_FILE.captures(line).and_then(|c| {
                c.iter()
                    .skip(1)
                    .flatten()
                    .next()
                    .map(|m| m.as_str().to_owned())
            }),
            Rythme::Facile(folders) => (line.ends_with(".ry")
                && !line.starts_with(char::is_whitespace)
                && folders.iter().any(|f| f.join(line).is_file()))
            .then(|| line.to_owned()),
        }
    }

    /// Reads one line of output.
    pub fn line(&mut self, raw: &str) {
        let line = ANSI.replace_all(raw.trim_end_matches(['\r', '\n']), "");
        let line = line.as_ref();
        self.tail.push(line.to_owned());
        if self.tail.len() > 80 {
            self.tail.remove(0);
        }
        if self.spoken.is_none() && !self.ours && self.results.is_empty() {
            self.spoken = spoken::Reader::starting(line);
        }
        if let Some(spoken) = &mut self.spoken {
            spoken.line(line, &mut self.results);
            if !self.ours {
                return;
            }
        }
        // Another runner may write in the same output: the rest is its own,
        // and what one of its failures says until bats starts.
        if let Some(bats) = &mut self.bats
            && (self.collecting.is_none() || bats::is_plan(line))
            && bats.line(line, &mut self.results)
        {
            self.collecting = None;
            return;
        }
        // The output of a failure, until its section ends.
        if let Some((i, section)) = self.collecting {
            let ends = match section {
                Section::Cargo => {
                    line.starts_with("---- ")
                        || line == "failures:"
                        || line.starts_with("test result:")
                }
                Section::Pytest => PYTEST_HEADER.is_match(line) || line.starts_with("===="),
                Section::Unittest(true) => line.starts_with("====") || line.starts_with("-----"),
                Section::Unittest(false) if line.starts_with("-----") => {
                    self.collecting = Some((i, Section::Unittest(true)));
                    return;
                }
                Section::Unittest(false) => line.starts_with("===="),
                Section::Go(all) => {
                    if line == "got:" || line.starts_with("panic: ") {
                        self.collecting = Some((i, Section::Go(true)));
                    }
                    let start = line.trim_start();
                    let more = all
                        || line == "got:"
                        || line.starts_with("panic: ")
                        || line.starts_with([' ', '\t']);
                    !more
                        || start.starts_with("--- ")
                        || start.starts_with("=== ")
                        || GO_END.is_match(line)
                }
                // The frame of a failure ends with an empty line.
                Section::Rythme(placed) => {
                    if line.trim_start().starts_with("--> ") {
                        self.collecting = Some((i, Section::Rythme(true)));
                    }
                    (placed && line.is_empty())
                        || RYTHME_TEST.is_match(line)
                        || RYTHME_BROKEN.is_match(line)
                        || self.rythme_file(line).is_some()
                }
            };
            if ends {
                self.collecting = None;
            } else {
                keep(&mut self.results[i].message, line);
                return;
            }
        }
        if self.rythme.is_some() {
            self.rythme_line(line);
            return;
        }
        if self.unittest.is_some() {
            self.unittest_line(line);
            return;
        }
        if self.cargo_line(line) {
            return;
        }
        if let Some(c) = CARGO_RUNNING.captures(line) {
            self.suite = c[2].to_owned();
            // It is built: what was said was not of the compiler.
            self.cargo_error = false;
            self.cargo_said.clear();
            return;
        }
        if let Some(rest) = line.trim_start().strip_prefix("Doc-tests ") {
            self.suite = format!("{} (doc)", rest.trim());
            return;
        }
        if let Some(c) = CARGO_TEST.captures(line) {
            let outcome = match &c[3] {
                "ok" => Outcome::Passed,
                "FAILED" => Outcome::Failed,
                _ => Outcome::Skipped,
            };
            // The line tells two examples apart until they are all known
            // (see `name_examples`).
            let rest = c.get(2).map(|m| m.as_str()).unwrap_or_default();
            let name = match rest.rfind("(line ") {
                Some(at) => {
                    let end = rest[at..].find(')').map_or(rest.len(), |end| at + end + 1);
                    format!("{}{}", &c[1], &rest[..end])
                }
                None => c[1].to_owned(),
            };
            self.push(self.suite.clone(), name, outcome, None);
            return;
        }
        if let Some(name) = line
            .strip_prefix("---- ")
            .and_then(|l| l.strip_suffix(" stdout ----"))
        {
            let short = name.split(" - ").next().unwrap_or(name);
            if let Some(i) = self
                .results
                .iter()
                .rposition(|r| (r.name == name || r.name == short) && r.outcome == Outcome::Failed)
            {
                self.collecting = Some((i, Section::Cargo));
            }
            return;
        }
        if let Some(c) = PYTEST.captures(line) {
            let outcome = match &c[3] {
                "PASSED" | "XFAIL" | "XPASS" => Outcome::Passed,
                "FAILED" | "ERROR" => Outcome::Failed,
                _ => Outcome::Skipped,
            };
            let key = (c[1].to_owned(), c[2].to_owned());
            // Named again when what comes after it fails (its teardown).
            match self
                .results
                .iter_mut()
                .find(|r| r.suite == key.0 && r.name == key.1)
            {
                Some(r) if outcome == Outcome::Failed => r.outcome = outcome,
                Some(_) => {}
                None => self.push(key.0, key.1, outcome, None),
            }
            return;
        }
        if let Some(c) = PYTEST_HEADER.captures(line) {
            if let Some(i) = self.failed_pytest(&c[1]) {
                self.collecting = Some((i, Section::Pytest));
            }
            return;
        }
        if let Some(c) = PYTEST_DURATION.captures(line) {
            if &c[2] == "call"
                && let Some(r) = self
                    .results
                    .iter_mut()
                    .find(|r| r.suite == c[3] && r.name == c[4])
            {
                r.ms = c[1]
                    .parse::<f64>()
                    .ok()
                    .map(|s| (s * 1000.0).round() as u64);
            }
            return;
        }
        self.go_line(line);
    }

    /// What the compiler of Rust says of a package that does not build: it
    /// is one failure, with its errors, as none of its tests ran. Returns
    /// whether the line can say nothing else: one that only starts with
    /// `error: ` may be written by a test, in any language.
    fn cargo_line(&mut self, line: &str) -> bool {
        if self.go_test.is_none()
            && let Some(c) = CARGO_BROKEN.captures(line)
        {
            self.cargo_error = false;
            let said = std::mem::take(&mut self.cargo_said);
            // Said again for its tests, once for its library.
            if !self
                .results
                .iter()
                .any(|r| r.suite == c[1] && r.name == c[1])
            {
                self.push(c[1].to_owned(), c[1].to_owned(), Outcome::Failed, None);
            }
            if let Some(r) = self
                .results
                .iter_mut()
                .find(|r| r.suite == c[1] && r.name == c[1])
            {
                r.message.push_str(&said);
            }
            return true;
        }
        if CARGO_ERROR.is_match(line) {
            self.cargo_error = true;
        }
        if self.cargo_error {
            keep(&mut self.cargo_said, line);
            self.cargo_error = !line.is_empty();
        }
        false
    }

    /// The file and the name, as pytest gives them, of a test of `unittest`:
    /// `test_a (test_cart.Basket.test_a)` is `Basket::test_a` in
    /// `tests/test_cart.py`.
    fn unittest_name(&self, test: &str, place: &str) -> (String, String) {
        let slashed = |path: &Path| path.to_string_lossy().replace('\\', "/");
        let folder = self.unittest.clone().unwrap_or_default();
        // A file that does not even load, or that has no test left.
        let whole = match place.strip_prefix("unittest.loader.") {
            Some(_) => test.to_owned(),
            None => place.to_owned(),
        };
        let parts: Vec<&str> = whole.split('.').collect();
        for end in (1..=parts.len()).rev() {
            let file = folder.join(parts[..end].join("/")).with_extension("py");
            if !self.root.join(&file).is_file() {
                continue;
            }
            let file = slashed(&file);
            let mut name = parts[end..].to_vec();
            if name.is_empty() {
                return (file.clone(), file);
            }
            if name.last() != Some(&test) {
                name.push(test);
            }
            return (file, name.join("::"));
        }
        let name = if place.ends_with(&format!(".{test}")) {
            place.to_owned()
        } else {
            format!("{place}.{test}")
        };
        (slashed(&folder), name)
    }

    /// A line of `python -m unittest -v`.
    fn unittest_line(&mut self, line: &str) {
        if let Some(c) = UNITTEST_WHY.captures(line) {
            // What several share (`setUpClass`) and each case of a test
            // (`test_a (…) (i=1)`) come here without a result before.
            let (suite, name) = self.unittest_name(&c[1], &c[2]);
            self.unittest_test = None;
            let i = self.unittest_result(suite, name, Outcome::Failed);
            self.collecting = Some((i, Section::Unittest(false)));
            return;
        }
        let mut rest = line;
        if let Some(c) = UNITTEST.captures(line) {
            self.unittest_test = Some(self.unittest_name(&c[1], &c[2]));
            rest = c.get(3).map_or("", |m| m.as_str());
        }
        if let Some(c) = UNITTEST_END.captures(rest)
            && let Some((suite, name)) = self.unittest_test.take()
        {
            let outcome = match &c[1] {
                "ok" | "expected failure" => Outcome::Passed,
                "FAIL" | "ERROR" | "unexpected success" => Outcome::Failed,
                _ => Outcome::Skipped,
            };
            self.unittest_result(suite, name, outcome);
        }
    }

    /// The result of a test of `unittest`, which may come again with why.
    fn unittest_result(&mut self, suite: String, name: String, outcome: Outcome) -> usize {
        let known = |r: &TestResult| r.suite == suite && r.name == name;
        if let Some(i) = self.results.iter().position(known) {
            if outcome == Outcome::Failed {
                self.results[i].outcome = outcome;
            }
            return i;
        }
        self.push(suite, name, outcome, None);
        self.results.len() - 1
    }

    /// The test of a header of pytest over a failure: `test_a`,
    /// `TestCart.test_a`, `test_a[1.5]`, and `test_a (i=1)` or `test_a [why]`
    /// for one of its subtests, whose test may be said to pass.
    fn failed_pytest(&mut self, header: &str) -> Option<usize> {
        // A file that does not even load: none of its tests ran, and pytest
        // then runs no other.
        if let Some(file) = header.strip_prefix("ERROR collecting ") {
            self.results.push(TestResult {
                suite: file.to_owned(),
                name: file.to_owned(),
                outcome: Outcome::Failed,
                ms: None,
                message: String::new(),
                shots: Vec::new(),
            });
            return Some(self.results.len() - 1);
        }
        let find = |results: &[TestResult], header: &str, failed: bool| {
            let (test, case) = header.split_at(header.find('[').unwrap_or(header.len()));
            let name = format!("{}{case}", test.replace('.', "::"));
            results.iter().rposition(|r| {
                (!failed || r.outcome == Outcome::Failed)
                    && (r.name == name || r.name.ends_with(&format!("::{name}")))
            })
        };
        if let Some(i) = find(&self.results, header, true) {
            return Some(i);
        }
        let end = [" (", " ["].iter().filter_map(|open| header.find(open));
        let i = find(&self.results, &header[..end.min()?], false)?;
        self.results[i].outcome = Outcome::Failed;
        Some(i)
    }

    /// A line of `go test`: what a test says, with `-v`, comes before its
    /// result; the name of the package, after those of all its tests.
    fn go_line(&mut self, line: &str) {
        if let Some(c) = GO_TEST.captures(line) {
            self.go_package = None;
            self.go_test = (&c[1] != "PAUSE").then(|| c[2].to_owned());
            if let Some(name) = &self.go_test {
                self.go_said.entry(name.clone()).or_default();
            }
            return;
        }
        if let Some(c) = GO_RESULT.captures(line) {
            let outcome = match &c[1] {
                "PASS" => Outcome::Passed,
                "FAIL" => Outcome::Failed,
                _ => Outcome::Skipped,
            };
            let ms = c[3]
                .parse::<f64>()
                .ok()
                .map(|s| (s * 1000.0).round() as u64);
            let said = self.go_said.remove(&c[2]).unwrap_or_default();
            self.go_test = None;
            self.go_result(c[2].to_owned(), outcome, ms, said);
            if outcome == Outcome::Failed {
                self.collecting = Some((self.results.len() - 1, Section::Go(false)));
            }
            return;
        }
        if let Some(c) = GO_BROKEN.captures(line) {
            self.go_package = None;
            self.go_broken.entry(c[1].to_owned()).or_default();
            self.push(c[1].to_owned(), c[1].to_owned(), Outcome::Failed, None);
            return;
        }
        if let Some(c) = GO_BUILDS.captures(line) {
            self.go_package = Some(c[1].to_owned());
            return;
        }
        if let Some(package) = &self.go_package
            && GO_ERROR.is_match(line)
        {
            keep(self.go_broken.entry(package.clone()).or_default(), line);
            return;
        }
        if (line.starts_with("ok ")
            || line.starts_with("ok\t")
            || line.starts_with("FAIL\t")
            || line.starts_with("FAIL "))
            && let Some(c) = GO_PACKAGE.captures(line)
        {
            // A test that ended the whole program (a time limit, an exit)
            // has no result: it is the last one that spoke. Else what is
            // around the tests failed, and the package says it.
            let failed = |i: &usize| self.results[*i].outcome == Outcome::Failed;
            if line.starts_with("FAIL") && !self.go_pending.iter().any(failed) {
                let name = self.go_test.take().unwrap_or_else(|| c[1].to_owned());
                let said = self.go_said.remove(&name).unwrap_or_default();
                self.go_result(name, Outcome::Failed, None, said);
            }
            self.go_said.clear();
            self.go_test = None;
            for i in self.go_pending.drain(..) {
                self.results[i].suite = c[1].to_owned();
            }
            return;
        }
        if let Some(said) = self.go_test.as_ref().and_then(|t| self.go_said.get_mut(t)) {
            keep(said, line);
        }
    }

    /// The result of a Go test, whose package is said later.
    fn go_result(&mut self, name: String, outcome: Outcome, ms: Option<u64>, said: String) {
        self.push(String::new(), name, outcome, ms);
        self.go_pending.push(self.results.len() - 1);
        if outcome == Outcome::Failed
            && let Some(r) = self.results.last_mut()
        {
            r.message = said;
        }
    }

    /// A line of `rythme test` or `facile test`: the file, then `✓` or `✗`
    /// and the name of each test, then why it failed.
    fn rythme_line(&mut self, line: &str) {
        if let Some(c) = RYTHME_TEST.captures(line) {
            // The list at the end names again those that failed, with
            // their place: `✗ name (tests/a.ry:3:1)`.
            let again = self.results.iter().any(|r| {
                r.outcome == Outcome::Failed
                    && c[2]
                        .strip_prefix(r.name.as_str())
                        .is_some_and(|rest| rest.starts_with(" (") && rest.contains(".ry:"))
            });
            if again {
                return;
            }
            let ms = c.get(3).and_then(|n| {
                let n = n.as_str().replace(',', ".").parse::<f64>().ok()?;
                Some(if &c[4] == "s" { n * 1000.0 } else { n }.round() as u64)
            });
            let failed = &c[1] == "✗";
            let outcome = if failed {
                Outcome::Failed
            } else {
                Outcome::Passed
            };
            self.push(self.suite.clone(), c[2].to_owned(), outcome, ms);
            self.said.clear();
            if failed {
                self.collecting = Some((self.results.len() - 1, Section::Rythme(false)));
            }
        } else if let Some(c) = RYTHME_BROKEN.captures(line) {
            // A file with errors: none of its tests ran.
            self.push(c[1].to_owned(), c[1].to_owned(), Outcome::Failed, None);
            if let Some(r) = self.results.last_mut() {
                r.message = std::mem::take(&mut self.said);
            }
        } else if let Some(file) = self.rythme_file(line) {
            self.suite = file;
            self.said.clear();
        } else if self.said.len() < MOST_MESSAGE {
            self.said.push_str(line);
            self.said.push('\n');
        }
    }

    fn push(&mut self, suite: String, name: String, outcome: Outcome, ms: Option<u64>) {
        self.results.push(TestResult {
            suite,
            name,
            outcome,
            ms,
            message: String::new(),
            shots: Vec::new(),
        });
    }

    /// Takes the tests told by reports: they say more than the lines did.
    pub(crate) fn told(&mut self, told: Vec<TestResult>) {
        if told.is_empty() {
            return;
        }
        // XCTest writes its own in its lines only.
        if !matches!(self.spoken, Some(spoken::Reader::Swift(_))) {
            self.results.clear();
            self.go_pending.clear();
        }
        self.results.extend(told);
        self.told = true;
    }

    /// The tests found, and the end of the output if there were none; with
    /// those of bats, what ShellCheck said after them, and how many did not
    /// run.
    pub fn finish(mut self) -> (Vec<TestResult>, String) {
        if let Some(spoken) = self.spoken.take() {
            spoken.finish(&mut self.results);
        }
        name_examples(&mut self.results);
        for r in &mut self.results {
            if let Some(said) = self.go_broken.remove(&r.suite)
                && r.name == r.suite
            {
                r.message = said;
            }
            let trimmed = r.message.trim_end().len();
            r.message.truncate(trimmed);
        }
        let bats = self.bats.map(|bats| (bats.unfinished(), bats.said));
        let (unfinished, said) = bats.unwrap_or_default();
        // Something else than a test may have gone wrong.
        let failed = |r: &TestResult| r.outcome == Outcome::Failed;
        let nowhere = self.told && !self.results.iter().any(failed);
        let mut tail = match self.results.is_empty() || nowhere {
            true => self.tail,
            false => said,
        };
        tail.extend(unfinished);
        (self.results, tail.join("\n"))
    }

    /// How many tests ended this way so far.
    pub fn count(&self, outcome: Outcome) -> usize {
        self.results.iter().filter(|r| r.outcome == outcome).count()
    }
}

/// Adds a line to what a test said, which has a limit.
pub(crate) fn keep(said: &mut String, line: &str) {
    if said.len() < MOST_MESSAGE {
        said.push_str(line);
        said.push('\n');
    }
}

/// The examples of the documentation are named after what they are about,
/// and their rank when it has several: the line that Cargo gives moves with
/// each change above it, and the test would seem to be another one.
fn name_examples(results: &mut [TestResult]) {
    let mut found: HashMap<(String, String), Vec<(usize, usize)>> = HashMap::new();
    for (i, r) in results.iter().enumerate() {
        if let Some(c) = CARGO_DOC.captures(&r.name) {
            let file = c[1].replace('\\', "/");
            let name = match c.get(2) {
                Some(item) => format!("{file} - {}", item.as_str()),
                None => file,
            };
            let line = c[3].parse().unwrap_or(0);
            found
                .entry((r.suite.clone(), name))
                .or_default()
                .push((line, i));
        }
    }
    for ((_, name), mut lines) in found {
        lines.sort_unstable();
        for (rank, (_, i)) in lines.into_iter().enumerate() {
            results[i].name = match rank {
                0 => name.clone(),
                _ => format!("{name} ({})", rank + 1),
            };
        }
    }
}

/// The folder a command runs its tests in: `cd site && …` goes there first.
pub fn folder_of(command: &str, root: &Path) -> PathBuf {
    let c = ELSEWHERE.captures(command);
    let folder = c.as_ref().and_then(|c| c.iter().skip(1).flatten().next());
    folder.map_or_else(|| root.to_path_buf(), |folder| root.join(folder.as_str()))
}

/// Tests that ran in a folder of the project name their files from there:
/// they are given from the root, so that a click or the agent finds them.
fn place_from(results: &mut [TestResult], command: &str, root: &Path) {
    let folder = folder_of(command, root);
    let Ok(inside) = folder.strip_prefix(root) else {
        return;
    };
    if inside.as_os_str().is_empty() {
        return;
    }
    let inside = inside.to_string_lossy().replace('\\', "/");
    let there = |file: &str| !root.join(file).is_file() && folder.join(file).is_file();
    for r in results {
        let same = r.name == r.suite;
        if there(&r.suite) {
            r.suite = format!("{inside}/{}", r.suite);
            if same {
                r.name = r.suite.clone();
            }
        }
        if r.outcome == Outcome::Failed {
            let whole = PLACE.replace_all(&r.message, |c: &regex::Captures| {
                if there(&c[1]) {
                    format!("{inside}/{}:{}", &c[1], &c[2])
                } else {
                    c[0].to_owned()
                }
            });
            r.message = whole.into_owned();
        }
    }
}

/// Go writes the file of a failure without its folder: it is given back,
/// from the root of the project, so that a click or the agent finds it.
fn place_in_go(results: &mut [TestResult], root: &Path) {
    let has = |r: &TestResult| r.outcome == Outcome::Failed && GO_PLACE.is_match(&r.message);
    if !results.iter().any(has) {
        return;
    }
    let never = AtomicBool::new(false);
    let (files, _) = vyron_filesystem::project::list_files(root, &Exclude::default(), &never);
    let modules = crate::go::modules(root, &files);
    for r in results.iter_mut().filter(|r| has(r)) {
        let Some(folder) = crate::go::folder_of(&r.suite, &modules) else {
            continue;
        };
        let whole = GO_PLACE.replace_all(&r.message, |c: &regex::Captures| {
            let file = folder.join(&c[2]);
            if !root.join(&file).is_file() {
                return c[0].to_owned();
            }
            let file = file.to_string_lossy().replace('\\', "/");
            format!("{}{file}{}", &c[1], &c[3])
        });
        r.message = whole.into_owned();
    }
}

/// The results Jest and Vitest write as JSON.
pub fn read_js(json: &str, root: &Path) -> Vec<TestResult> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for file in v["testResults"].as_array().into_iter().flatten() {
        let path = file["name"].as_str().unwrap_or_default();
        let suite = Path::new(path).strip_prefix(root).map_or_else(
            |_| path.to_owned(),
            |p| p.to_string_lossy().replace('\\', "/"),
        );
        let tests = file["assertionResults"].as_array().into_iter().flatten();
        for t in tests {
            let name = t["fullName"]
                .as_str()
                .or_else(|| t["title"].as_str())
                .unwrap_or_default()
                .to_owned();
            let outcome = match t["status"].as_str() {
                Some("passed") => Outcome::Passed,
                Some("failed") => Outcome::Failed,
                _ => Outcome::Skipped,
            };
            let message: String = t["failureMessages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            out.push(TestResult {
                suite: suite.clone(),
                name,
                outcome,
                ms: t["duration"].as_f64().map(|d| d.round() as u64),
                message: ANSI
                    .replace_all(&message, "")
                    .chars()
                    .take(MOST_MESSAGE)
                    .collect(),
                shots: Vec::new(),
            });
        }
    }
    out
}

/// How far a run is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    /// How many tests passed so far.
    pub passed: usize,
    /// How many failed.
    pub failed: usize,
    /// How many were skipped.
    pub skipped: usize,
    /// The last line read.
    pub line: String,
}

/// A small hash, the same from one version of VYRON to the next.
pub fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The most files Git does not follow whose dates are read: beyond, what the
/// project makes is not ignored, and it changes all the time.
const MOST_UNTRACKED: usize = 10_000;

/// The state of the code: its commit, a hash of its changes and, when there
/// are files that Git neither follows nor ignores, a hash of what tells that
/// they changed. None when it cannot be told.
pub fn code_state(root: &Path) -> Option<String> {
    let git = |args: &[&str]| {
        vyron_git::command(root)?
            .args(args)
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| o.stdout)
    };
    let head = git(&["rev-parse", "HEAD"])?;
    let diff = git(&["diff", "--no-ext-diff", "--no-textconv", "HEAD"]).unwrap_or_default();
    // Those of the whole repository, as `diff` does.
    let others = [
        "ls-files",
        "--others",
        "--exclude-standard",
        "-z",
        "--",
        ":/",
    ];
    let others = git(&others)?;
    let head = String::from_utf8_lossy(&head).trim().to_owned();
    let mut state = format!("{}:{:016x}", &head[..head.len().min(12)], fnv(&diff));
    // Written as before when there are none: the runs kept still compare.
    if !others.is_empty() {
        let names = others.split(|b| *b == 0).filter(|name| !name.is_empty());
        if names.clone().count() > MOST_UNTRACKED {
            return None;
        }
        let mut said = String::new();
        for name in names {
            let name = String::from_utf8_lossy(name);
            // What it holds is not read: it may be very big.
            let on_disk = std::fs::symlink_metadata(root.join(&*name)).ok();
            let date = on_disk.as_ref().and_then(|m| m.modified().ok());
            let date = date.and_then(|date| date.duration_since(UNIX_EPOCH).ok());
            let size = on_disk.map(|m| m.len());
            said.push_str(&format!("{name}\0{size:?} {date:?}\0"));
        }
        state.push_str(&format!(":{:016x}", fnv(said.as_bytes())));
    }
    Some(state)
}

/// A command of tests as somebody would type it to read what it prints:
/// without the options that write the results in the file of [`run`].
pub fn to_read(command: &str) -> String {
    if !command.contains("{json}") && !command.contains(reports::HERE) {
        return command.to_owned();
    }
    let ours = |word: &str| {
        word.contains("{json}")
            || word.contains(reports::HERE)
            || matches!(word, "--json" | "--reporter=json" | "--outputFile")
    };
    // `--log-junit {reports}/phpunit.xml`, `--logger trx`.
    let before = |word: &str| {
        matches!(
            word,
            "--output-junit"
                | "--results-directory"
                | "--log-junit"
                | "--out"
                | "--xunit-output"
                | "--reporter-option"
                | "--logger"
                | "--reporter"
                | "--test-reporter=junit"
                | "--reporter=junit"
        )
    };
    let words: Vec<&str> = command.split(' ').collect();
    let mut kept: Vec<&str> = Vec::new();
    let mut i = 0;
    while let Some(word) = words.get(i) {
        let next = words.get(i + 1).copied().unwrap_or_default();
        let is_value = ours(next) || matches!(next, "trx" | "xunit");
        i += 1;
        if before(word) {
            // Its value goes with it.
            i += usize::from(is_value && !word.contains('='));
        } else if *word == "--format" && matches!(next, "json" | "progress") {
            i += 1;
        } else if !ours(word) {
            kept.push(word);
        }
    }
    kept.join(" ")
}

/// The file where a runner writes its results. It goes with the run that
/// made it, however that one ends.
struct Results(PathBuf);

impl Results {
    /// The most bytes read of it.
    const MOST: u64 = 64 * 1024 * 1024;

    /// What the tests wrote there: nothing of another file, that a link would
    /// lead to.
    fn text(&self, room: Option<&dyn Room>) -> Option<String> {
        let meta = std::fs::symlink_metadata(&self.0).ok()?;
        (meta.is_file() && meta.len() <= Self::MOST)
            .then(|| std::fs::read(&self.0).ok())
            .flatten()
            .and_then(|text| String::from_utf8(text_here(room, text)).ok())
    }
}

impl Drop for Results {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Runs the tests, saying how far they are, on this computer or in a `room`.
/// Blocks until they end or `cancel` is set; `may` is asked again just before
/// they start.
pub fn run(
    root: &Path,
    command: &str,
    room: Option<Arc<dyn Room>>,
    may: &dyn Fn() -> bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Run {
    let within = Within {
        room,
        ..Within::default()
    };
    run_within(within, root, command, may, cancel, progress).0
}

/// The same, asking the tool of the tests which lines they run through. The
/// run is there when they ran, whether the lines could be told or not.
pub fn run_measured(
    root: &Path,
    command: &str,
    room: Option<Arc<dyn Room>>,
    may: &dyn Fn() -> bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> (Option<Run>, Result<Covered, Lack>) {
    let Some(plan) = written_for(room.clone(), || plan(command, root)) else {
        return (None, Err(Lack::Never));
    };
    let lack = || {
        let needs = plan.needs.as_ref();
        needs.map_or(Lack::Nothing, |needs| needs.lack())
    };
    if plan.command.is_empty() {
        return (None, Err(lack()));
    }
    let within = Within {
        room,
        ..Within::default()
    };
    let mut covered = Covered::default();
    let asked = Some((&plan, &mut covered));
    let (mut run, _) = run_asked(within, root, command, asked, may, cancel, progress);
    if run.results.is_empty()
        && let Some(needs) = &plan.needs
        && needs.said_by(&run.tail)
    {
        return (None, Err(lack()));
    }
    run.part_of = plan.some.then(|| command.to_owned());
    // Some are told that a failure is none, or they would measure nothing.
    if run.exit == Some(0) && run.count(Outcome::Failed) > 0 {
        run.exit = Some(1);
    }
    let covered = match covered.files.is_empty() {
        false => Ok(Covered {
            at: run.at,
            command: command.to_owned(),
            ..covered
        }),
        true => Err(lack()),
    };
    (Some(run), covered)
}

/// What the tests are held in.
#[derive(Debug, Default)]
pub struct Within {
    /// The longest they run, from their start.
    pub limit: Option<Duration>,
    /// The variables given to them, or taken away.
    pub env: Vec<(OsString, Option<OsString>)>,
    /// What starts them: see [`Order::through`].
    pub through: Vec<OsString>,
    /// Where they can write their results, when it is not in the temporary
    /// folder of the computer.
    pub temp: Option<PathBuf>,
    /// Another place than this computer to run them in.
    pub room: Option<Arc<dyn Room>>,
}

/// The same, held `within` limits: and whether the time is what stopped them.
pub fn run_within(
    within: Within,
    root: &Path,
    command: &str,
    may: &dyn Fn() -> bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> (Run, bool) {
    run_asked(within, root, command, None, may, cancel, progress)
}

/// Runs the tests of `command`: with another one that also measures their
/// lines, when it is `asked`, whose reports it reads before they go.
fn run_asked(
    within: Within,
    root: &Path,
    command: &str,
    mut asked: Option<(&Plan, &mut Covered)>,
    may: &dyn Fn() -> bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> (Run, bool) {
    let mut run = Run {
        at: jiff::Timestamp::now().as_second(),
        command: command.to_owned(),
        ..Run::default()
    };
    let id = match TaskId::random() {
        Ok(id) => id,
        Err(e) => {
            run.tail = e.to_string();
            return (run, false);
        }
    };
    // Named after the run: another one of the same folder has its own.
    let temp = within.temp.unwrap_or_else(std::env::temp_dir);
    let room = within.room.as_deref();
    let place = temp.join(format!("vyron-tests-{id}"));
    // Its name where the tests run.
    let name = match room {
        Some(_) => format!("/tmp/vyron-tests-{id}"),
        None => place.to_string_lossy().into_owned(),
    };
    let json = Results(place.with_extension("json"));
    let json_name = format!("{name}.json");
    let plan = asked.as_ref().map(|(plan, _)| *plan);
    let folder = match reports::Folder::of(command, place, name.clone(), plan) {
        Ok(folder) => folder,
        Err(e) => {
            run.tail = e.to_string();
            return (run, false);
        }
    };
    if let (Some(room), Some(folder)) = (room, &folder)
        && let Err(why) = room.lend(folder.place(), &name)
    {
        run.tail = why;
        return (run, false);
    }
    // What the tests wrote elsewhere than here.
    let bring = || {
        let Some(room) = room else { return };
        if let Some(folder) = &folder {
            room.bring(&name, folder.place());
        }
        if command.contains("{json}") {
            room.bring(&json_name, &json.0);
        }
    };
    // Those a tool leaves in the project, when nothing else tells its tests.
    let left = Reader::needs_reports(command).then(|| reports::Before::of(root));
    let mut env = within.env;
    for (name, value) in [
        ("CARGO_TERM_COLOR", "never"),
        ("NO_COLOR", "1"),
        ("FORCE_COLOR", "0"),
        ("PY_COLORS", "0"),
        ("CI", "1"),
    ] {
        env.push((name.into(), Some(value.into())));
    }
    if let (Some(plan), Some(folder)) = (plan, &folder) {
        let own = plan.env.iter();
        env.extend(own.map(|(name, value)| ((*name).into(), Some(folder.put_in(value)))));
    }
    if let (true, Some(folder)) = (reports::names_its_own(command), &folder) {
        env.extend(folder.of_playwright());
    }
    let lines_left = plan
        .and_then(|plan| plan.left)
        .map(|left| covered::Before::of(folder_of(command, root).join(left)));
    let whole = |command: &str| {
        written_for(within.room.clone(), || {
            reports::Folder::put(folder.as_ref(), command).replace("{json}", &quote(&json_name))
        })
    };
    let order = Order {
        id,
        command: whole(plan.map_or(command, |plan| &plan.command)),
        through: within.through.clone(),
        folder: root.to_path_buf(),
        room: within.room.clone(),
        limit: within.limit,
        env: env.clone(),
        // Rythme writes the marks of the tests on one output and why they
        // failed on the other, and Go does the like: only one pipe for both
        // keeps their order.
        outputs: match Reader::mixes_outputs(command) {
            true => Outputs::Together,
            false => Outputs::Apart,
        },
        may,
    };
    // Where the shell does not go, Git is not asked either: nothing at all
    // starts.
    let state = || {
        process::shell_starts_in(root)
            .then(|| code_state(root))
            .flatten()
    };
    let before = state();
    let mut reader = Reader::of(command, root);
    let mut last_sent = Instant::now();
    let done = process::run(order, cancel, &mut |step| {
        let Step::Line(line) = step else {
            return;
        };
        let line = String::from_utf8_lossy(line);
        reader.line(&line);
        if last_sent.elapsed() > Duration::from_millis(100) {
            last_sent = Instant::now();
            progress(Progress {
                passed: reader.count(Outcome::Passed),
                failed: reader.count(Outcome::Failed),
                skipped: reader.count(Outcome::Skipped),
                line: ANSI.replace_all(line.trim_end(), "").into_owned(),
            });
        }
    });
    run.took_ms = done.took().as_millis() as u64;
    match done.ended() {
        Ended::Succeeded => run.exit = Some(0),
        Ended::Failed(code) => run.exit = *code,
        Ended::Stopped | Ended::TimedOut => run.stopped = true,
        Ended::NotStarted(why) => {
            run.tail.clone_from(why);
            bring();
            return (run, false);
        }
        Ended::Lost => {}
    }
    // Code that changed meanwhile: nobody knows which one the tests saw.
    run.state = before.filter(|before| state().as_ref() == Some(before));
    if let (Some((plan, covered)), Some(folder)) = (&mut asked, &folder)
        && !run.stopped
    {
        if let (Some(then), Ok(id)) = (&plan.then, TaskId::random()) {
            // It writes the report of what the tests left.
            let order = Order {
                id,
                command: whole(then),
                through: within.through,
                folder: root.to_path_buf(),
                room: within.room.clone(),
                limit: Some(Duration::from_secs(120)),
                env,
                outputs: Outputs::Together,
                may,
            };
            // What it could not say is not there to be read.
            let _ = process::run(order, cancel, &mut |_| {});
        }
        bring();
        let mut files = folder.files();
        files.extend(lines_left.iter().flat_map(covered::Before::written));
        **covered = covered::read(files, &folder_of(command, root), root, room);
    } else {
        bring();
    }
    let mut told = folder
        .as_ref()
        .map(|folder| folder.read(root, room))
        .unwrap_or_default();
    if let Some(left) = left {
        told.extend(left.read_new(root, room));
    }
    let by_report = !told.is_empty();
    reader.told(told);
    let (mut results, tail) = reader.finish();
    place_in_go(&mut results, root);
    reports::find_files(&mut results, root);
    place_from(&mut results, command, root);
    run.tail = tail;
    if by_report && run.exit == Some(0) {
        run.tail.clear();
    }
    if let Some(text) = json.text(room) {
        results.extend(read_js(&text, root));
        if !results.is_empty() {
            run.tail.clear();
        }
    }
    run.results = results;
    (run, *done.ended() == Ended::TimedOut)
}

/// The runs kept for a project, one per line of a file.
#[derive(Debug, Clone)]
pub struct History {
    /// The file.
    pub file: PathBuf,
    /// Those an older VYRON left, taken over in it.
    older: Vec<PathBuf>,
}

/// The most runs kept.
pub const MOST_RUNS: usize = 60;
/// The most of them that ran a part of the tests only: running one again and
/// again while it is repaired does not push out what all of them said.
const MOST_PARTS: usize = 20;

/// Adds a run to those kept, oldest first, and forgets what is too much.
pub fn push(runs: &mut Vec<Run>, run: Run) {
    runs.push(run);
    let mut parts = runs.iter().filter(|r| r.part_of.is_some()).count();
    runs.retain(|r| {
        let extra = r.part_of.is_some() && parts > MOST_PARTS;
        parts -= usize::from(extra);
        !extra
    });
    runs.drain(..runs.len().saturating_sub(MOST_RUNS));
}

/// Where the tests are now: the last run of all of them, with what those that
/// ran some of them again said since. None when nothing was run.
pub fn now(runs: &[Run]) -> Option<Run> {
    let whole = runs.iter().rposition(|r| r.part_of.is_none());
    let mut now = runs.get(whole.unwrap_or(0))?.clone();
    for later in &runs[whole.unwrap_or(0) + 1..] {
        let mut place: HashMap<String, usize> = now
            .results
            .iter()
            .enumerate()
            .map(|(i, r)| (r.key(), i))
            .collect();
        for r in &later.results {
            match place.get(&r.key()) {
                Some(i) => now.results[*i] = r.clone(),
                None => {
                    place.insert(r.key(), now.results.len());
                    now.results.push(r.clone());
                }
            }
        }
        // The code changed since: the tests did not all see the same one.
        now.state = now
            .state
            .filter(|state| later.state.as_ref() == Some(state));
    }
    Some(now)
}

impl History {
    /// The history of a project, in a folder of VYRON.
    pub fn of_project(dir: &Path, project: &Project) -> History {
        History {
            file: project.file(dir, ".jsonl"),
            older: project.older(dir),
        }
    }

    /// That an older VYRON kept of the folder `root`.
    pub fn of(dir: &Path, root: &Path) -> History {
        History {
            file: dir.join(crate::kept_name(root, "jsonl")),
            older: Vec::new(),
        }
    }

    /// The runs, oldest first. An error when the file cannot be read: it is
    /// then never written over.
    pub fn read(&self) -> std::io::Result<Vec<Run>> {
        let lines = lines::read(&self.file)?;
        Ok(lines.into_iter().filter_map(|line| line.says).collect())
    }

    /// Adds a run, forgetting the oldest beyond [`MOST_RUNS`]. A line that
    /// is not understood, of a newer VYRON perhaps, stays. The secrets are
    /// masked: in those an older VYRON kept, too.
    pub fn add(&self, run: &Run) -> std::io::Result<()> {
        let mut runs = lines::read::<Run>(&self.file)?;
        for line in &mut runs {
            if let Some(old) = line.says.as_ref().filter(|old| !old.masked) {
                *line = Line::new(old.masked())?;
            }
        }
        runs.push(Line::new(run.masked())?);
        let is_part = |line: &Line<Run>| line.says.as_ref().is_some_and(|r| r.part_of.is_some());
        let mut parts = runs.iter().filter(|line| is_part(line)).count();
        runs.retain(|line| {
            let extra = is_part(line) && parts > MOST_PARTS;
            parts -= usize::from(extra);
            !extra
        });
        lines::write(&self.file, &runs, MOST_RUNS)
    }

    /// Forgets every run.
    pub fn clear(&self) -> std::io::Result<()> {
        // Those of an older VYRON first: they would come back.
        for file in self.older.iter().chain([&self.file]) {
            match std::fs::remove_file(file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }
}

/// A test, across the runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Stats {
    /// Where it lives.
    pub suite: String,
    /// Its name.
    pub name: String,
    /// How it ended in each run, oldest first; `None` when it was not in
    /// the run.
    pub outcomes: Vec<Option<Outcome>>,
    /// How it ended last.
    pub last: Outcome,
    /// How many times it went from passing to failing or back.
    pub flips: usize,
    /// Whether it passes or fails by chance.
    pub flaky: bool,
    /// Whether it failed in the last run and passed in the one before.
    pub broke: bool,
    /// How many runs it failed in.
    pub failures: usize,
    /// How many runs it was in.
    pub runs: usize,
    /// How long it takes, its median.
    pub median_ms: Option<u64>,
    /// What it said when it failed last.
    pub message: String,
    /// The pictures kept of then.
    pub shots: Vec<String>,
}

impl Stats {
    /// What tells it from the others.
    pub fn key(&self) -> String {
        format!("{}\u{1f}{}", self.suite, self.name)
    }
}

/// The tests across the runs, in the order of the last run they were in.
pub fn analyse(runs: &[Run]) -> Vec<Stats> {
    let mut order: Vec<String> = Vec::new();
    let mut by: HashMap<String, Stats> = HashMap::new();
    // Per test, the outcomes seen for each state of the code.
    let mut seen: HashMap<String, BTreeMap<String, (bool, bool)>> = HashMap::new();
    let n = runs.len();
    for (i, run) in runs.iter().enumerate() {
        for r in &run.results {
            let key = r.key();
            let s = by.entry(key.clone()).or_insert_with(|| {
                order.push(key.clone());
                Stats {
                    suite: r.suite.clone(),
                    name: r.name.clone(),
                    outcomes: vec![None; n],
                    last: r.outcome,
                    flips: 0,
                    flaky: false,
                    broke: false,
                    failures: 0,
                    runs: 0,
                    median_ms: None,
                    message: String::new(),
                    shots: Vec::new(),
                }
            });
            s.outcomes[i] = Some(r.outcome);
            s.last = r.outcome;
            s.runs += 1;
            if r.outcome == Outcome::Failed {
                s.failures += 1;
                s.shots.clone_from(&r.shots);
                if !r.message.is_empty() {
                    s.message = r.message.clone();
                }
            }
            if let Some(state) = &run.state {
                let e = seen
                    .entry(key)
                    .or_default()
                    .entry(state.clone())
                    .or_default();
                match r.outcome {
                    Outcome::Passed => e.0 = true,
                    Outcome::Failed => e.1 = true,
                    Outcome::Skipped => {}
                }
            }
        }
    }
    let mut out = Vec::new();
    for key in order {
        // Each key of `order` was put in `by` with it.
        let Some(mut s) = by.remove(&key) else {
            continue;
        };
        let decided: Vec<Outcome> = s
            .outcomes
            .iter()
            .flatten()
            .copied()
            .filter(|o| *o != Outcome::Skipped)
            .collect();
        s.flips = decided.windows(2).filter(|w| w[0] != w[1]).count();
        let same_code = seen
            .get(&key)
            .is_some_and(|m| m.values().any(|(pass, fail)| *pass && *fail));
        s.flaky = same_code || s.flips >= 3;
        s.broke = decided.len() >= 2
            && decided[decided.len() - 1] == Outcome::Failed
            && decided[decided.len() - 2] == Outcome::Passed;
        let mut times: Vec<u64> = runs
            .iter()
            .flat_map(|r| r.results.iter())
            .filter(|r| r.key() == key && r.outcome != Outcome::Skipped)
            .filter_map(|r| r.ms)
            .collect();
        times.sort_unstable();
        s.median_ms = times.get(times.len() / 2).copied();
        out.push(s);
    }
    // The order of the last run of them all first.
    if let Some(last) = now(runs) {
        let place: HashMap<String, usize> = last
            .results
            .iter()
            .enumerate()
            .map(|(i, r)| (r.key(), i))
            .collect();
        out.sort_by_key(|s| place.get(&s.key()).copied().unwrap_or(usize::MAX));
    }
    out
}

static PLACE: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"((?:\b[A-Za-z]:[/\\])?[A-Za-z0-9_.\-/\\]+\.(?:rs|ry|py|go|js|ts|jsx|tsx|mjs|cjs|mts|cts|rb|java|kt|kts|groovy|scala|cs|fs|vb|cpp|cxx|cc|c|h|hh|hpp|hxx|m|mm|swift|dart|php|ex|exs|zig|sh|bash|zsh|ksh|bats)):(\d+)",
    )
});

// `  File "/home/nora/shop/tests/test_cart.py", line 13, in test_ab`.
static PYTHON_PLACE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r#"File "([^"]+\.pyi?)", line (\d+)"#));

/// The places a failure points at, `(file, line from 1)`, those of the
/// project first; once each.
pub fn places(message: &str, root: &Path) -> Vec<(PathBuf, usize)> {
    let mut out: Vec<(PathBuf, usize)> = Vec::new();
    // A path ends at the first space, but that of the project may have some.
    let mut message = std::borrow::Cow::Borrowed(message);
    for root in [root.to_path_buf(), process::plain(root)] {
        let root = root.to_string_lossy();
        let odd = |c: char| !c.is_ascii_alphanumeric() && !"_.-/\\:?".contains(c);
        if root.contains(odd) && message.contains(&*root) {
            let inside = message.replace(&format!("{root}/"), "");
            message = inside.replace(&format!("{root}\\"), "").into();
        }
    }
    let message = &*message;
    let found = PLACE.captures_iter(message);
    for c in found.chain(PYTHON_PLACE.captures_iter(message)) {
        let raw = c[1].trim_start_matches("./");
        let path = Path::new(raw);
        // On Windows the root may start with `\\?\`, which no program writes.
        let rel = path
            .strip_prefix(root)
            .or_else(|_| path.strip_prefix(process::plain(root)))
            .unwrap_or(path)
            .to_path_buf();
        // `\src\a.rs`, from the top of the disk, is not absolute on Windows.
        if rel.has_root() || !root.join(&rel).is_file() {
            continue;
        }
        let line = c[2].parse().unwrap_or(1);
        if !out.contains(&(rel.clone(), line)) {
            out.push((rel, line));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Go and pytest write no empty line after what a test prints.
    #[test]
    fn a_line_that_starts_with_error_hides_no_result() {
        let read = |lines: &str| {
            let mut reader = Reader::default();
            lines.lines().for_each(|l| reader.line(l));
            reader.finish().0
        };
        let all = |results: &[TestResult]| -> Vec<String> {
            let one = |r: &TestResult| format!("{} {} {:?}", r.suite, r.name, r.outcome);
            results.iter().map(one).collect()
        };
        let go = read(
            "=== RUN   TestA\nerror: the shop is closed\n--- PASS: TestA (0.00s)\n\
             === RUN   TestB\nerror: the till is empty\n    a_test.go:14: bad\n\
             --- FAIL: TestB (0.00s)\nFAIL\nFAIL\texample.com/shop\t0.002s\n",
        );
        let wanted = [
            "example.com/shop TestA Passed",
            "example.com/shop TestB Failed",
        ];
        assert_eq!(all(&go), wanted);
        assert_eq!(
            go[1].message,
            "error: the till is empty\n    a_test.go:14: bad"
        );
        let python = read("error: first\na.py::test_a PASSED\na.py::test_b FAILED\n");
        assert_eq!(all(&python), ["a.py test_a Passed", "a.py test_b Failed"]);
        let rust = read(
            "     Running tests/buy.rs (target/debug/deps/buy-0123456789abcdef)\n\
             test a ... FAILED\nerror: test failed, to rerun pass `--test buy`\n\
             \x20    Running tests/sell.rs (target/debug/deps/sell-0123456789abcdef)\n\
             test b ... ok\n",
        );
        assert_eq!(all(&rust), ["buy a Failed", "sell b Passed"]);
    }

    fn read(text: &str) -> Vec<TestResult> {
        let mut r = Reader::default();
        for l in text.lines() {
            r.line(l);
        }
        r.finish().0
    }

    #[test]
    fn reads_cargo() {
        let out = read(
            "     Running unittests src/lib.rs (target/debug/deps/vyron_core-0123456789abcdef)\n\
             \n\
             running 3 tests\n\
             test tests::adds ... ok\n\
             test tests::slow ... ignored, takes long\n\
             test tests::breaks ... FAILED\n\
             \n\
             failures:\n\
             \n\
             ---- tests::breaks stdout ----\n\
             \n\
             thread 'tests::breaks' panicked at src/lib.rs:12:9:\n\
             assertion `left == right` failed\n\
             \n\
             failures:\n\
                 tests::breaks\n\
             \n\
             test result: FAILED. 1 passed; 1 failed; 1 ignored\n\
                  Running tests/workbench.rs (target/debug/deps/workbench-fedcba9876543210)\n\
             test opens ... ok\n\
                Doc-tests vyron_core\n\
             test src/lib.rs - add (line 5) ... ok\n",
        );
        assert_eq!(out.len(), 5);
        assert_eq!(out[0].suite, "vyron_core");
        assert_eq!(out[0].outcome, Outcome::Passed);
        assert_eq!(out[1].outcome, Outcome::Skipped);
        assert_eq!(out[2].outcome, Outcome::Failed);
        assert!(out[2].message.contains("panicked at src/lib.rs:12:9"));
        assert!(!out[2].message.contains("failures:"));
        assert_eq!(out[3].suite, "workbench");
        assert_eq!(out[4].suite, "vyron_core (doc)");
        assert_eq!(out[4].name, "src/lib.rs - add");
    }

    #[test]
    fn each_example_of_the_documentation_of_rust_has_its_name() {
        // They end in any order, and the lines move from a run to the next.
        let out = read(
            "   Doc-tests shop\n\
             test src/cart.rs - cart::Cart<T>::add (line 32) ... FAILED\n\
             test src/cart.rs - cart::Cart<T>::add (line 12) - compile ... ok\n\
             test src\\lib.rs - (line 3) ... ok\n\
             test src/lib.rs - total (line 9) ... ignored\n\
             \n\
             ---- src/cart.rs - cart::Cart<T>::add (line 32) stdout ----\n\
             Test executable failed (exit status: 101).\n\
             \n\
             failures:\n",
        );
        let names: Vec<&str> = out.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "src/cart.rs - cart::Cart<T>::add (2)",
                "src/cart.rs - cart::Cart<T>::add",
                "src/lib.rs",
                "src/lib.rs - total",
            ]
        );
        assert!(out[0].message.contains("exit status: 101"), "{out:?}");
        // One that must panic keeps its name.
        let out = read("test tests::no - should panic ... ok\n");
        assert_eq!(out[0].name, "tests::no");
    }

    #[test]
    fn a_package_of_rust_that_does_not_build_is_one_failure() {
        let out = read(
            "   Compiling shop v0.1.0 (/home/nora/shop)\n\
             warning: unused variable: `x`\n\
             \x20--> src/other.rs:1:1\n\
             \n\
             error[E0308]: mismatched types\n\
             \x20 --> src/cart.rs:14:13\n\
             \x20  |\n\
             note: function defined here\n\
             \n\
             For more information about this error, try `rustc --explain E0308`.\n\
             error: could not compile `shop` (lib) due to 1 previous error\n\
             warning: build failed, waiting for other jobs to finish...\n\
             error: could not compile `shop` (lib test) due to 1 previous error\n",
        );
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!((&*out[0].suite, &*out[0].name), ("shop", "shop"));
        assert_eq!(out[0].outcome, Outcome::Failed);
        assert!(
            out[0]
                .message
                .starts_with("error[E0308]: mismatched types\n  --> src/cart.rs:14:13")
        );
        assert!(!out[0].message.contains("other.rs"), "{out:?}");
        assert!(!out[0].message.contains("For more"), "{out:?}");
    }

    #[test]
    fn reads_unittest() {
        let dir = std::env::temp_dir().join(format!("vyron-unittest-read-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("shop/tests")).unwrap();
        for file in ["test_cart.py", "test_broken.py"] {
            std::fs::write(dir.join("shop/tests").join(file), "").unwrap();
        }
        let text = "\
test_broken (unittest.loader._FailedTest.test_broken) ... ERROR
test_a (test_cart.Basket.test_a) ... said
ok
test_ab (test_cart.Basket.test_ab)
What it says. ... FAIL
test_old (test_cart.Basket) ... ok
test_known (test_cart.Basket.test_known) ... expected failure
test_skip (test_cart.Basket.test_skip) ... skipped 'later'
test_sub (test_cart.Basket.test_sub) ... \n  test_sub (test_cart.Basket.test_sub) (i=1) ... FAIL
setUpClass (test_cart.Other) ... ERROR

======================================================================
ERROR: test_broken (unittest.loader._FailedTest.test_broken)
----------------------------------------------------------------------
ImportError: Failed to import test module: test_broken

======================================================================
FAIL: test_ab (test_cart.Basket.test_ab)
What it says.
----------------------------------------------------------------------
Traceback (most recent call last):
  File \"/home/nora/shop/tests/test_cart.py\", line 13, in test_ab
AssertionError: 1 != 2

======================================================================
FAIL: test_sub (test_cart.Basket.test_sub) (i=1)
----------------------------------------------------------------------
AssertionError: 1 != 0

----------------------------------------------------------------------
Ran 7 tests in 0.001s
";
        let read = |command: &str, root: &Path| {
            let mut reader = Reader::of(command, root);
            text.lines().for_each(|l| reader.line(l));
            let mut results = reader.finish().0;
            place_from(&mut results, command, root);
            results
        };
        let from_top = read("python3 -m unittest discover -v -s shop/tests", &dir);
        let inside = read("cd shop && python3 -m unittest discover -v -s tests", &dir);
        assert_eq!(from_top, inside, "the same names from the root");
        let shown: Vec<(&str, Outcome)> = from_top.iter().map(|r| (&*r.name, r.outcome)).collect();
        use Outcome::{Failed, Passed, Skipped};
        assert_eq!(
            shown,
            [
                ("shop/tests/test_broken.py", Failed),
                ("Basket::test_a", Passed),
                ("Basket::test_ab", Failed),
                ("Basket::test_old", Passed),
                ("Basket::test_known", Passed),
                ("Basket::test_skip", Skipped),
                ("Basket::test_sub", Failed),
                ("Other::setUpClass", Failed),
            ]
        );
        assert!(
            from_top[1..]
                .iter()
                .all(|r| r.suite == "shop/tests/test_cart.py")
        );
        assert!(
            from_top[0].message.contains("Failed to import"),
            "{from_top:?}"
        );
        assert!(
            from_top[2].message.ends_with("AssertionError: 1 != 2"),
            "{from_top:?}"
        );
        assert!(!from_top[6].message.contains("Ran 7"), "{from_top:?}");
        // Python writes its places its own way.
        let file = dir.join("shop/tests/test_cart.py");
        let message = format!("  File \"{}\", line 13, in test_ab", file.display());
        let place = (PathBuf::from("shop/tests/test_cart.py"), 13);
        assert_eq!(places(&message, &dir), [place]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_pytest() {
        let out = read(
            "tests/test_math.py::test_add PASSED                    [ 33%]\n\
             tests/test_math.py::test_div FAILED                    [ 66%]\n\
             tests/test_math.py::TestBig::test_skip SKIPPED (later) [100%]\n\
             \n\
             =================================== FAILURES ===================================\n\
             ___________________________________ test_div ___________________________________\n\
             \n\
                 def test_div():\n\
             >       assert 1 / 0\n\
             E       ZeroDivisionError: division by zero\n\
             \n\
             tests/test_math.py:7: ZeroDivisionError\n\
             ============================= slowest durations ==============================\n\
             0.25s call     tests/test_math.py::test_add\n\
             0.01s setup    tests/test_math.py::test_add\n\
             =========================== short test summary info ============================\n\
             FAILED tests/test_math.py::test_div - ZeroDivisionError: division by zero\n",
        );
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].suite, "tests/test_math.py");
        assert_eq!(out[0].ms, Some(250));
        assert_eq!(out[1].outcome, Outcome::Failed);
        assert!(out[1].message.contains("ZeroDivisionError"));
        assert!(out[1].message.contains("tests/test_math.py:7"));
        assert_eq!(out[2].name, "TestBig::test_skip");
        assert_eq!(out[2].outcome, Outcome::Skipped);
    }

    #[test]
    fn reads_go() {
        let out = read(
            "=== RUN   TestAdd\n\
             --- PASS: TestAdd (0.00s)\n\
             === RUN   TestDiv\n\
             --- FAIL: TestDiv (0.12s)\n\
             \x20   math_test.go:14: got 1, want 2\n\
             === RUN   TestTable\n\
             === RUN   TestTable/small\n\
             --- PASS: TestTable (0.00s)\n\
             \x20   --- PASS: TestTable/small (0.00s)\n\
             FAIL\n\
             FAIL\texample.com/calc\t0.130s\n\
             === RUN   TestOther\n\
             --- SKIP: TestOther (0.00s)\n\
             ok  \texample.com/calc/other\t0.002s\n",
        );
        assert_eq!(out.len(), 5);
        assert_eq!(out[1].name, "TestDiv");
        assert_eq!(out[1].ms, Some(120));
        assert_eq!(out[1].message, "    math_test.go:14: got 1, want 2");
        assert_eq!(out[3].name, "TestTable/small");
        assert_eq!(out[3].suite, "example.com/calc");
        assert_eq!(out[4].suite, "example.com/calc/other");
        assert_eq!(out[4].outcome, Outcome::Skipped);
    }

    /// What Go 1.27 writes with `-v`, on both outputs.
    #[test]
    fn reads_why_go_tests_fail() {
        let out = read(
            "# example.com/shop/broken [example.com/shop/broken.test]\n\
             broken/b.go:3:23: cannot use \"a\" (untyped string constant) as int value\n\
             === RUN   TestFine\n\
             --- PASS: TestFine (0.00s)\n\
             === RUN   TestBoom\n\
             --- FAIL: TestBoom (0.00s)\n\
             panic: assignment to entry in nil map [recovered, repanicked]\n\
             \n\
             goroutine 21 [running]:\n\
             example.com/shop/boom.TestBoom(0xc000082e00?)\n\
             \t/home/nora/shop/boom/b_test.go:6 +0x28\n\
             FAIL\texample.com/shop/boom\t0.005s\n\
             FAIL\texample.com/shop/broken [build failed]\n\
             === RUN   TestTotal\n\
             printed by the program\n\
             \x20   cart_test.go:8: Total(2) = 4, want 5\n\
             \x20       second line\n\
             --- FAIL: TestTotal (0.00s)\n\
             === RUN   TestPar\n\
             === RUN   TestPar/a\n\
             === PAUSE TestPar/a\n\
             === RUN   TestPar/b\n\
             === PAUSE TestPar/b\n\
             === CONT  TestPar/a\n\
             \x20   cart_test.go:20: a bad\n\
             === CONT  TestPar/b\n\
             \x20   cart_test.go:21: log b\n\
             --- FAIL: TestPar (0.00s)\n\
             \x20   --- FAIL: TestPar/a (0.00s)\n\
             \x20   --- PASS: TestPar/b (0.00s)\n\
             === RUN   ExampleTotal\n\
             --- FAIL: ExampleTotal (0.00s)\n\
             got:\n\
             4\n\
             want:\n\
             5\n\
             FAIL\n\
             FAIL\texample.com/shop/cart\t0.002s\n\
             ?   \texample.com/shop/empty\t[no test files]\n\
             === RUN   TestLong\n\
             panic: test timed out after 1s\n\
             \trunning tests:\n\
             \t\tTestLong (1s)\n\
             FAIL\texample.com/shop/long\t1.006s\n\
             === RUN   TestQuick\n\
             --- PASS: TestQuick (0.00s)\n\
             PASS\n\
             exit status 3\n\
             FAIL\texample.com/shop/main\t0.002s\n\
             FAIL\n",
        );
        let of = |name: &str| {
            let r = out.iter().find(|r| r.name == name).unwrap();
            (r.suite.as_str(), r.outcome, r.message.as_str())
        };
        let boom = of("TestBoom");
        assert_eq!(boom.0, "example.com/shop/boom");
        assert!(boom.2.starts_with("panic: assignment"), "{}", boom.2);
        assert!(boom.2.ends_with("b_test.go:6 +0x28"), "{}", boom.2);
        // One that does not build is not silent because the others pass.
        let broken = "example.com/shop/broken";
        assert_eq!(
            of(broken),
            (
                broken,
                Outcome::Failed,
                "broken/b.go:3:23: cannot use \"a\" (untyped string constant) as int value"
            )
        );
        let cart = "example.com/shop/cart";
        assert_eq!(
            of("TestTotal"),
            (
                cart,
                Outcome::Failed,
                "printed by the program\n    cart_test.go:8: Total(2) = 4, want 5\n        second line"
            )
        );
        assert_eq!(
            of("TestPar/a"),
            (cart, Outcome::Failed, "    cart_test.go:20: a bad")
        );
        assert_eq!(of("TestPar/b"), (cart, Outcome::Passed, ""));
        assert_eq!(
            of("ExampleTotal"),
            (cart, Outcome::Failed, "got:\n4\nwant:\n5")
        );
        // No result was written for this one, nor for what follows the tests.
        let long = of("TestLong");
        assert_eq!((long.0, long.1), ("example.com/shop/long", Outcome::Failed));
        assert!(long.2.starts_with("panic: test timed out"), "{}", long.2);
        let main = "example.com/shop/main";
        assert_eq!(of(main), (main, Outcome::Failed, ""));
        assert_eq!(out.len(), 11, "{out:?}");
    }

    #[test]
    fn a_go_failure_has_its_place_in_the_project() {
        let dir = std::env::temp_dir().join(format!("vyron-radar-go-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("server/cart")).unwrap();
        std::fs::write(dir.join("server/go.mod"), "module example.com/shop\n").unwrap();
        std::fs::write(dir.join("server/cart/cart_test.go"), "package cart\n").unwrap();
        let mut results = vec![result("TestTotal", Outcome::Failed)];
        results[0].suite = "example.com/shop/cart".into();
        results[0].message = "    cart_test.go:8: no\n    other.go:2: x".into();
        place_in_go(&mut results, &dir);
        assert_eq!(
            results[0].message,
            "    server/cart/cart_test.go:8: no\n    other.go:2: x"
        );
        assert_eq!(
            places(&results[0].message, &dir),
            [(Path::new("server/cart/cart_test.go").to_path_buf(), 8)]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What pytest 9 writes for names with spaces, subtests and a teardown.
    #[test]
    fn reads_every_test_of_pytest() {
        let out = read(
            "tests/test_cart.py::test_param[a b] FAILED              [ 40%]\n\
             tests/test_cart.py::test_param[1.5] FAILED              [ 60%]\n\
             tests/test_cart.py::CartCase::test_sub \n\
             tests/test_cart.py::CartCase::test_sub PASSED           [ 80%]\n\
             tests/test_cart.py::test_end PASSED                     [100%]\n\
             tests/test_cart.py::test_end ERROR                      [100%]\n\
             \n\
             ==================================== ERRORS ====================================\n\
             ________________________ ERROR at teardown of test_end _________________________\n\
             E       OSError: gone\n\
             ____________________ ERROR collecting tests/test_broken.py _____________________\n\
             E   ModuleNotFoundError: No module named 'nothing_here'\n\
             =================================== FAILURES ===================================\n\
             _______________________________ test_param[a b] ________________________________\n\
             E       AssertionError: assert 'a b' == 'c'\n\
             _______________________________ test_param[1.5] ________________________________\n\
             E       AssertionError: assert 1.5 == 'c'\n\
             ___________________________ CartCase.test_sub (i=1) ____________________________\n\
             E               AssertionError: 1 != 0\n\
             ============================== slowest durations ===============================\n\
             0.25s call     tests/test_cart.py::test_param[a b]\n\
             =========================== short test summary info ============================\n\
             FAILED tests/test_cart.py::test_param[a b] - AssertionError: assert 'a b' ==...\n\
             SUBFAILED(i=1) tests/test_cart.py::CartCase::test_sub - AssertionError: 1 != 0\n",
        );
        let found: Vec<(&str, Outcome, &str)> = out
            .iter()
            .map(|r| {
                (
                    r.name.as_str(),
                    r.outcome,
                    r.message.trim_start_matches("E ").trim(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                (
                    "test_param[a b]",
                    Outcome::Failed,
                    "AssertionError: assert 'a b' == 'c'"
                ),
                (
                    "test_param[1.5]",
                    Outcome::Failed,
                    "AssertionError: assert 1.5 == 'c'"
                ),
                (
                    "CartCase::test_sub",
                    Outcome::Failed,
                    "AssertionError: 1 != 0"
                ),
                ("test_end", Outcome::Failed, "OSError: gone"),
                (
                    "tests/test_broken.py",
                    Outcome::Failed,
                    "ModuleNotFoundError: No module named 'nothing_here'"
                ),
            ]
        );
        assert_eq!(out[0].ms, Some(250));
    }

    #[test]
    fn reads_jest_and_vitest_json() {
        let root = Path::new("/p");
        let json = r#"{"testResults":[{"name":"/p/src/sum.test.js","assertionResults":[
            {"fullName":"sum adds","status":"passed","duration":3},
            {"fullName":"sum fails","status":"failed","duration":12.4,"failureMessages":["Error: \u001b[31mnope\u001b[39m\n    at src/sum.test.js:9:5"]},
            {"title":"later","status":"pending"}]}]}"#;
        let out = read_js(json, root);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].suite, "src/sum.test.js");
        assert_eq!(out[1].ms, Some(12));
        assert!(out[1].message.starts_with("Error: nope"));
        assert_eq!(out[2].name, "later");
        assert_eq!(out[2].outcome, Outcome::Skipped);
        assert!(read_js("not json", root).is_empty());
    }

    fn result(name: &str, outcome: Outcome) -> TestResult {
        TestResult {
            suite: "s".into(),
            name: name.into(),
            outcome,
            ms: Some(10),
            message: if outcome == Outcome::Failed {
                format!("{name} failed")
            } else {
                String::new()
            },
            shots: Vec::new(),
        }
    }

    #[test]
    fn finds_flaky_and_broken_tests() {
        use Outcome::*;
        let run = |state: &str, list: &[(&str, Outcome)]| Run {
            state: Some(state.into()),
            results: list.iter().map(|(n, o)| result(n, *o)).collect(),
            ..Run::default()
        };
        let runs = vec![
            run(
                "a",
                &[("steady", Passed), ("chance", Passed), ("broke", Passed)],
            ),
            run(
                "a",
                &[("steady", Passed), ("chance", Failed), ("broke", Passed)],
            ),
            run(
                "b",
                &[
                    ("steady", Passed),
                    ("chance", Passed),
                    ("broke", Failed),
                    ("new", Passed),
                ],
            ),
        ];
        let stats = analyse(&runs);
        let get = |n: &str| stats.iter().find(|s| s.name == n).unwrap();
        assert!(!get("steady").flaky);
        assert!(get("chance").flaky, "passed and failed on the same code");
        assert!(!get("chance").broke);
        assert!(get("broke").broke);
        assert!(!get("broke").flaky);
        assert_eq!(get("broke").message, "broke failed");
        assert_eq!(get("new").outcomes, vec![None, None, Some(Passed)]);
        assert_eq!(get("chance").failures, 1);
        assert_eq!(get("chance").median_ms, Some(10));
        assert_eq!(stats[3].name, "new");
    }

    #[test]
    fn keeps_runs_and_runs_commands() {
        let dir = std::env::temp_dir().join(format!("vyron-test-radar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let history = History::of(&dir.join("keep"), &dir);
        assert!(history.read().unwrap().is_empty());
        for i in 0..(MOST_RUNS + 2) {
            history
                .add(&Run {
                    at: i as i64,
                    ..Run::default()
                })
                .unwrap();
        }
        let runs = history.read().unwrap();
        assert_eq!(runs.len(), MOST_RUNS);
        assert_eq!(runs[0].at, 2);
        // A line of a VYRON to come, then a run: both are there.
        let mut text = std::fs::read_to_string(&history.file).unwrap();
        text.insert_str(0, "{\"at\": \"a new shape\"}\n");
        std::fs::write(&history.file, text).unwrap();
        history.add(&Run::default()).unwrap();
        let text = std::fs::read_to_string(&history.file).unwrap();
        assert!(text.starts_with("{\"at\": \"a new shape\"}\n"), "{text}");
        assert_eq!(history.read().unwrap().len(), MOST_RUNS);
        // Not readable: said, and left alone.
        std::fs::write(&history.file, [0xff, 0xfe, 0x00]).unwrap();
        assert!(history.read().is_err());
        assert!(history.add(&Run::default()).is_err());
        assert_eq!(std::fs::read(&history.file).unwrap(), [0xff, 0xfe, 0x00]);
        history.clear().unwrap();
        assert!(history.read().unwrap().is_empty());

        std::fs::write(dir.join("calc_test.go"), "").unwrap();
        if cfg!(unix) {
            let cancel = AtomicBool::new(false);
            let run = run(
                &dir,
                "printf '=== RUN   TestA\\n--- FAIL: TestA (0.50s)\\n    calc_test.go:3: no\\nFAIL\\tcalc\\t0.5s\\n'; exit 1",
                None,
                &|| true,
                &cancel,
                &mut |_| {},
            );
            assert_eq!(run.exit, Some(1));
            assert_eq!(run.results.len(), 1);
            assert_eq!(run.results[0].suite, "calc");
            assert_eq!(
                places(&run.results[0].message, &dir),
                [(PathBuf::from("calc_test.go"), 3)]
            );
            let broken = super::run(
                &dir,
                "echo 'error: could not compile'; exit 101",
                None,
                &|| true,
                &cancel,
                &mut |_| {},
            );
            assert!(broken.results.is_empty());
            assert!(broken.tail.contains("could not compile"));
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// A program the tests left behind holds their output open: the last
    /// line is read all the same, though it has no line break.
    #[cfg(unix)]
    #[test]
    fn the_last_line_is_not_lost_without_a_line_break() {
        let dir = std::env::temp_dir();
        let start = Instant::now();
        let run = run(
            &dir,
            "sleep 20 & printf 'error: one\\nerror: the last'; exit 101",
            None,
            &|| true,
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert!(start.elapsed() < Duration::from_secs(15), "it was waited");
        assert_eq!(run.exit, Some(101));
        assert!(run.tail.ends_with("error: one\nerror: the last"), "{run:?}");
    }

    /// The tests ended, and what they wrote is still being read: not a line
    /// of it is left out.
    #[cfg(unix)]
    #[test]
    fn no_line_is_lost_as_the_tests_end() {
        let dir = std::env::temp_dir();
        let run = run(
            &dir,
            "sleep 1.1; i=0; while [ $i -lt 5000 ]; do i=$((i+1)); echo said $i; done",
            None,
            &|| true,
            &AtomicBool::new(false),
            &mut |_| {},
        );
        let last = run.tail.lines().count();
        let expected: Vec<String> = (5001 - last..=5000).map(|i| format!("said {i}")).collect();
        assert!(last > 10 && run.tail.lines().eq(expected.iter()), "{run:?}");
    }

    #[test]
    fn a_place_is_of_the_project_when_its_path_is_whole() {
        let dir = std::env::temp_dir().join(format!("vyron-radar-at-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("app/src")).unwrap();
        std::fs::write(dir.join("app/src/sum.js"), "").unwrap();
        std::fs::write(dir.join("other.js"), "").unwrap();
        let root = dir.join("app").canonicalize().unwrap();
        // As a program writes it, without the `\\?\` of Windows.
        let whole = process::plain(&root);
        let at = |path: &Path| places(&format!("at sum ({}:3:5)", path.display()), &root);
        let sum = Path::new("src").join("sum.js");
        assert_eq!(at(&sum), [(sum.clone(), 3)]);
        assert_eq!(at(&whole.join(&sum)), [(sum, 3)]);
        // Nor is a file beside it taken for one of the project.
        assert_eq!(at(&whole.with_file_name("other.js")), []);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The tests started by the person receive what a terminal would give
    /// them; those of the agent, all but what it names.
    #[test]
    fn the_tests_receive_the_variables_not_left_out() {
        // One that Cargo gives to every test.
        const GIVEN: &str = "CARGO_MANIFEST_DIR";
        let given = std::env::var(GIVEN).unwrap();
        let command = if cfg!(windows) {
            format!("echo [%{GIVEN}%]")
        } else {
            format!("echo \"[${GIVEN}]\"")
        };
        let said = |without: &[OsString]| {
            let cancel = AtomicBool::new(false);
            let within = Within {
                env: without.iter().map(|name| (name.clone(), None)).collect(),
                ..Within::default()
            };
            let folder = std::env::temp_dir();
            run_within(within, &folder, &command, &|| true, &cancel, &mut |_| {})
                .0
                .tail
        };
        let all = said(&[]);
        assert!(all.contains(&given), "{given} is not in {all:?}");
        assert!(!said(&[GIVEN.into()]).contains(&given));
    }

    #[test]
    fn the_tests_run_in_the_folder_as_the_disk_names_it() {
        let dir = std::env::temp_dir().join(format!("vyron-radar-in-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let done = run(
            &dir,
            "echo ran> \"its mark.txt\"",
            None,
            &|| true,
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert_eq!(done.exit, Some(0), "{}", done.tail);
        let mark = std::fs::read_to_string(dir.join("its mark.txt")).unwrap();
        assert_eq!(mark.trim(), "ran");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn read_rythme(command: &str, text: &str) -> Vec<TestResult> {
        read_rythme_in(Path::new("no-such-folder"), command, text)
    }

    fn read_rythme_in(root: &Path, command: &str, text: &str) -> Vec<TestResult> {
        let mut r = Reader::of(command, root);
        for l in text.lines() {
            r.line(l);
        }
        r.finish().0
    }

    #[test]
    fn reads_rythme_in_any_language() {
        // What `rythme test` 4.0.0 wrote, in French.
        let out = read_rythme(
            "rythme --lang fr test",
            "Exécution de 2 test(s) de tests/a_test.ry\n\
             \u{20} ✓ ok é (a)\n\
             \u{20} ✗ ko (600 ms)\n\
             erreur[E015]: assertion échouée : les valeurs sont différentes\n\
             \u{20}--> tests/a_test.ry:5:3\n\
             \u{20} |\n\
             5 |   assert_eq(double(3) 7)\n\
             \u{20} |   ^^^^^^^^^^^^^^^^^^^^^^\n\
             \u{20} |\n\
             \u{20} = note: obtenu :  6\n\
             \u{20}     attendu : 7\n\
             \n\
             erreur[E003]: nom inconnu `totl`\n\
             \u{20}--> tests/bad_test.ry:1:5\n\
             \n\
             ✗ tests/bad_test.ry : le fichier a des erreurs, ses tests n'ont pas pu être lancés\n\
             Exécution de 1 test(s) de tests/greeting_test.ry\n\
             \u{20} ✓ hello\n\
             Tests échoués :\n\
             \u{20} ✗ ko (tests/a_test.ry:3:1)\n\
             3 fichier(s), 3 test(s) : 2 réussi(s), 1 échoué(s) (601 ms)\n",
        );
        let short: Vec<_> = out
            .iter()
            .map(|r| (r.suite.as_str(), r.name.as_str(), r.outcome, r.ms))
            .collect();
        assert_eq!(
            short,
            [
                ("tests/a_test.ry", "ok é (a)", Outcome::Passed, None),
                ("tests/a_test.ry", "ko", Outcome::Failed, Some(600)),
                (
                    "tests/bad_test.ry",
                    "tests/bad_test.ry",
                    Outcome::Failed,
                    None
                ),
                ("tests/greeting_test.ry", "hello", Outcome::Passed, None),
            ]
        );
        assert!(out[1].message.contains("attendu : 7"));
        assert!(!out[1].message.contains("totl"));
        assert!(out[2].message.contains("nom inconnu `totl`"));
    }

    #[test]
    fn reads_facile_and_leaves_the_marks_of_others() {
        let text = "tests/site_test.ry\n\
                    \u{20} ✓ the home page answers\n\
                    \u{20} ✓ the tools (1.25 s)\n\
                    1 file(s), 2 test(s): 2 passed, 0 failed (3.86 s)\n";
        let dir = std::env::temp_dir().join(format!("vyron-test-facile-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("site/tests")).unwrap();
        std::fs::write(dir.join("site/tests/site_test.ry"), "").unwrap();
        let out = read_rythme_in(&dir, "facile test site", text);
        assert_eq!(read_rythme_in(&dir, "cd site && facile test", text), out);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].suite, "tests/site_test.ry");
        assert_eq!(out[1].name, "the tools");
        assert_eq!(out[1].ms, Some(1250));
        // Jest draws the same marks, and writes its results as JSON.
        assert!(read_rythme("npx jest --json --outputFile={json}", text).is_empty());
        assert!(read_rythme("cargo test -p rythme", text).is_empty());
        // A folder of that name: what Cargo says is read.
        for command in [
            "cd rythme && cargo test",
            "cargo test -p rythme && cargo test -p b",
        ] {
            let out = read_rythme(command, "test a ... ok\n");
            assert_eq!(out.len(), 1, "{command}");
        }
    }

    #[test]
    fn reads_what_a_test_of_rythme_prints_and_long_messages() {
        // What `rythme test` 4.0.0 wrote, in English then in German.
        let text = "Running 4 test(s) of src/my dir/g h_test.ry\n\
             a file x.ry\n\
             ✓ mark\n\
             \u{20} ✓ after\n\
             \u{20} ✗ para\n\
             error[E021]: boom\n\
             \n\
             second para\n\
             \u{20}--> src/my dir/g h_test.ry:7:15\n\
             \u{20} |\n\
             \u{20} = more about this error: `rythme explain E021`\n\
             \n\
             \u{20} ✓ slow (1,05 s)\n\
             2 von 4 Test(s) von tests/a_test.ry werden ausgeführt\n\
             \u{20} ✗ late (1,10 s)\n\
             Fehler[E015]: x\n\
             \u{20}--> tests/a_test.ry:5:3\n\
             \n\
             Fehlgeschlagene Tests:\n\
             \u{20} ✗ para (src/my dir/g h_test.ry:7:1)\n\
             \u{20} ✗ late (tests/a_test.ry:4:1)\n";
        let out = read_rythme("rythme test", text);
        let short: Vec<_> = out
            .iter()
            .map(|r| (r.suite.as_str(), r.name.as_str(), r.ms))
            .collect();
        assert_eq!(
            short,
            [
                ("src/my dir/g h_test.ry", "after", None),
                ("src/my dir/g h_test.ry", "para", None),
                ("src/my dir/g h_test.ry", "slow", Some(1050)),
                ("tests/a_test.ry", "late", Some(1100)),
            ]
        );
        assert!(out[1].message.contains("second para"));
        assert!(out[1].message.contains("h_test.ry:7:15"));
    }

    #[test]
    fn reads_the_files_of_rythme_in_its_eight_languages() {
        for header in [
            "Running 1 test(s) of tests/a b.ry",
            "Running 1 of 3 test(s) of tests/a b.ry",
            "Exécution de 1 test(s) de tests/a b.ry",
            "Exécution de 1 test(s) sur 3 de tests/a b.ry",
            "Ejecutando 1 prueba(s) de tests/a b.ry",
            "Ejecutando 1 de 3 prueba(s) de tests/a b.ry",
            "Executando 1 teste(s) de tests/a b.ry",
            "Executando 1 de 3 teste(s) de tests/a b.ry",
            "Esecuzione di 1 test di tests/a b.ry",
            "Esecuzione di 1 test su 3 di tests/a b.ry",
            "1 Test(s) von tests/a b.ry werden ausgeführt",
            "1 von 3 Test(s) von tests/a b.ry werden ausgeführt",
            "正在运行 tests/a b.ry 的 1 个测试",
            "正在运行 tests/a b.ry 的 1 个测试（共 3 个）",
            "tests/a b.ry の 1 個のテストを実行中",
            "tests/a b.ry の 3 個中 1 個のテストを実行中",
        ] {
            let out = read_rythme("rythme test", &format!("{header}\n  ✓ ok\n"));
            assert_eq!(out[0].suite, "tests/a b.ry", "{header}");
        }
        for broken in [
            "✗ tests/bad.ry: the file has errors",
            "✗ tests/bad.ry : le fichier a des erreurs",
            "✗ tests/bad.ry：文件有错误",
        ] {
            let out = read_rythme("rythme test", broken);
            assert_eq!(out.len(), 1, "{broken}");
            assert_eq!(out[0].outcome, Outcome::Failed);
        }
    }

    #[test]
    fn a_test_of_rythme_keeps_its_file_when_it_runs_alone() {
        let text = "Running 1 test(s)\n  ✓ works\n";
        let suite =
            |root: &Path, command: &str| read_rythme_in(root, command, text)[0].suite.clone();
        let none = Path::new("no-such-folder");
        assert_eq!(suite(none, "rythme test tests/a.ry"), "tests/a.ry");
        assert_eq!(
            suite(none, "rythme test ./tests/a.ry --filter w"),
            "tests/a.ry"
        );
        assert_eq!(suite(none, "rythme test 'tests/a b.ry'"), "tests/a b.ry");
        assert_eq!(suite(none, "rythme test a.ry b.ry"), "");
        // The only file with tests of the project.
        let dir = std::env::temp_dir().join(format!("vyron-test-only-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        std::fs::write(dir.join("tests/a.ry"), "test \"works\" = assert(true)\n").unwrap();
        std::fs::write(dir.join("tests/tools.ry"), "fn f(x) = x\n").unwrap();
        assert_eq!(suite(&dir, "rythme test"), "tests/a.ry");
        std::fs::write(dir.join("tests/b.ry"), "test \"b\" = assert(true)\n").unwrap();
        assert_eq!(suite(&dir, "rythme test"), "");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Cargo says which program it starts on one output, and that program its
    /// tests on the other: each keeps its own.
    #[test]
    #[cfg(unix)]
    fn the_two_outputs_of_cargo_keep_their_order() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("vyron-test-cargo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("cargo");
        let script = "#!/bin/sh\ni=0; while [ $i -lt 40 ]; do i=$((i+1))\n\
            echo \"     Running tests/s$i.rs (target/debug/deps/s$i-0123456789abcdef)\" >&2\n\
            echo \"test in_s$i ... ok\"; done\n";
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        for command in ["./cargo test", "./cargo +stable -q test --no-fail-fast"] {
            let stop = AtomicBool::new(false);
            let run = run(&dir, command, None, &|| true, &stop, &mut |_| {});
            assert_eq!(run.count(Outcome::Passed), 40);
            let own = |r: &TestResult| r.name == format!("in_{}", r.suite);
            assert!(run.results.iter().all(own), "{:?}", run.results);
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    #[cfg(unix)]
    fn the_two_outputs_of_rythme_keep_their_order() {
        // A program called `rythme` that writes as it does: the marks on
        // one output, why a test failed on the other.
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("vyron-test-order-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("rythme");
        let script = "#!/bin/sh\nfor f in a b; do\n\
            echo \"Running 40 test(s) of tests/$f.ry\"\n\
            i=0; while [ $i -lt 20 ]; do i=$((i+1))\n\
            echo \"  ✗ ko$i\"; printf 'error: no\\n --> tests/a.ry:1:1\\n\\n' >&2\n\
            echo \"  ✓ ok$i\"; done; done\nexit 1\n";
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        for _ in 0..5 {
            let run = run(
                &dir,
                "./rythme test",
                None,
                &|| true,
                &AtomicBool::new(false),
                &mut |_| {},
            );
            assert_eq!(run.exit, Some(1));
            assert_eq!(run.count(Outcome::Passed), 40);
            assert_eq!(run.count(Outcome::Failed), 40);
            assert!(
                run.results
                    .iter()
                    .all(|r| { r.message.contains("--> ") == (r.outcome == Outcome::Failed) })
            );
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn suggests_the_tests_of_rythme_and_of_facile() {
        let dir = std::env::temp_dir().join(format!("vyron-test-rythme-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("rythme.toml"), "name = \"a\"\n").unwrap();
        let s = suggest(&dir);
        assert_eq!(
            (s[0].kind, s[0].command.as_str()),
            (Kind::Rythme, "rythme test")
        );
        std::fs::write(dir.join("app.ry"), "fn run_app(x) = x\n").unwrap();
        assert_eq!(suggest(&dir)[0].command, "rythme test");
        std::fs::write(dir.join("app.ry"), "app(\"a\")\n").unwrap();
        assert_eq!(suggest(&dir)[0].command, "facile test");
        // The place of a failure opens in the editor.
        assert_eq!(
            places(" --> app.ry:1:3", &dir),
            [(PathBuf::from("app.ry"), 1)]
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn suggests_the_tests_of_the_projects_inside() {
        let dir = std::env::temp_dir().join(format!("vyron-test-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in [
            ("Cargo.toml", "[workspace]\nmembers = [\"a\"]\n"),
            ("a/Cargo.toml", "[package]\nname = \"a\"\n"),
            (
                "web app/package.json",
                r#"{"devDependencies":{"vitest":"4"}}"#,
            ),
            ("held/go.mod", "module h\n"),
            ("held/a_test.go", "package h\n"),
        ] {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let commands = |may: &dyn Fn(&Path) -> bool| -> Vec<String> {
            let found = suggest_all(&dir, may).into_iter();
            found.map(|s| s.command).collect()
        };
        let all = commands(&|_| true);
        assert_eq!(all[0], "cargo test --workspace --no-fail-fast");
        assert!(all[1].starts_with("cd held && go test"), "{all:?}");
        assert!(all[2].starts_with("cd \"web app\" && npx "), "{all:?}");
        assert_eq!(all.len(), 3);
        // One that is not trusted is not offered.
        let free = commands(&|folder| !folder.ends_with("held"));
        assert_eq!(free, [all[0].clone(), all[2].clone()]);
        // The project alone, for the agent and the proof.
        assert_eq!(suggest(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Written by bats 1.13.0: a test that passes does not say its file.
    #[test]
    fn reads_bats() {
        let dir = std::env::temp_dir().join(format!("vyron-test-bats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        let cart = "#!/usr/bin/env bats\n\n@test \"adds two\" {\n  true\n}\n\n\
                    @test 'fails here' {\n  false\n}\n";
        std::fs::write(dir.join("tests/cart.bats"), cart).unwrap();
        let till = "@test \"adds two\" {\n  true\n}\n@test \"a \\\"word\\\"\" { true; }\n";
        std::fs::write(dir.join("tests/till.bats"), till).unwrap();
        assert_eq!(
            suggest(&dir)
                .iter()
                .map(|s| s.command.as_str())
                .collect::<Vec<_>>(),
            match cfg!(windows) && process::which("bats").is_none() {
                true => Vec::new(),
                false => vec!["bats --timing -r tests"],
            }
        );
        let said = "1..4\nok 1 adds two in 2ms\nnot ok 2 fails here in 12ms\n\
                    # (in test file tests/cart.bats, line 8)\n#   `false' failed\n# said hi\n\
                    ok 3 adds two in 1ms\nok 4 a \"word\" in 1ms # skip later\n";
        let mut reader = Reader::of("bats --timing -r tests", &dir);
        said.lines().for_each(|line| reader.line(line));
        let (found, tail) = reader.finish();
        let of = |r: &TestResult| (r.suite.clone(), r.name.clone(), r.outcome, r.ms);
        let is = |suite: &str, name: &str, outcome, ms| {
            (suite.to_owned(), name.to_owned(), outcome, Some(ms))
        };
        assert_eq!(
            found.iter().map(of).collect::<Vec<_>>(),
            [
                is("tests/cart.bats", "adds two", Outcome::Passed, 2),
                is("tests/cart.bats", "fails here", Outcome::Failed, 12),
                is("tests/till.bats", "adds two", Outcome::Passed, 1),
                is("tests/till.bats", "a \"word\"", Outcome::Skipped, 1),
            ]
        );
        assert_eq!(tail, "");
        assert_eq!(
            found[1].message,
            "(in test file tests/cart.bats:8)\n  `false' failed\nsaid hi"
        );
        assert_eq!(
            places(&found[1].message, &dir),
            [(PathBuf::from("tests/cart.bats"), 8)]
        );
        // From another folder, and another tool that writes the same way: they
        // are its tests, and no file of bats is said to have them.
        let mut reader = Reader::of("cd shop && node --test", &dir);
        said.lines().for_each(|line| reader.line(line));
        let found = reader.finish().0;
        assert_eq!(found.len(), 4);
        assert!(found.iter().all(|r| r.suite.is_empty()));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn suggests_commands() {
        let dir = std::env::temp_dir().join(format!("vyron-test-suggest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(suggest(&dir).is_empty());
        std::fs::write(dir.join("Cargo.toml"), "[workspace]\n").unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"devDependencies":{"vitest":"4"}}"#,
        )
        .unwrap();
        let s = suggest(&dir);
        assert_eq!(s[0].command, "cargo test --workspace --no-fail-fast");
        assert_eq!(s[1].kind, Kind::Js);
        assert!(s[1].command.contains("{json}"));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn run_until(dir: &Path, command: &str, cancel: &AtomicBool) -> Run {
        run(dir, command, None, &|| true, cancel, &mut |_| {})
    }

    fn run_quietly(dir: &Path, command: &str) -> Run {
        run_until(dir, command, &AtomicBool::new(false))
    }

    /// A folder of its own for a test.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-radar-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Runs Jest or Vitest twice at once in one folder: each reads its own
    /// results, not those of the other.
    #[test]
    fn two_runs_at_once_keep_their_own_results() {
        let dir = folder("twice");
        let run_of = |name: &str, other: &str| {
            let json = format!(
                r#"{{"testResults":[{{"name":"{name}.test.js","assertionResults":[{{"fullName":"{name}","status":"passed"}}]}}]}}"#
            );
            std::fs::write(dir.join(format!("{name}.json")), json).unwrap();
            // Neither ends before both have written.
            let command = if cfg!(windows) {
                format!(
                    "copy /y {name}.json \"{{json}}\" >NUL& echo.> {name}.ready& \
                     for /L %i in (1,1,60) do @if not exist {other}.ready ping -n 2 127.0.0.1 >NUL"
                )
            } else {
                format!(
                    "cp {name}.json \"{{json}}\"; : > {name}.ready; \
                     i=0; while [ ! -f {other}.ready ] && [ $i -lt 600 ]; do i=$((i+1)); sleep 0.1; done"
                )
            };
            run_quietly(&dir, &command)
        };
        let (cart, till) = std::thread::scope(|scope| {
            let cart = scope.spawn(|| run_of("cart", "till"));
            let till = run_of("till", "cart");
            (cart.join().unwrap(), till)
        });
        let names = |run: &Run| {
            let names = run.results.iter().map(|r| r.name.clone());
            names.collect::<Vec<_>>()
        };
        assert_eq!(names(&cart), ["cart"]);
        assert_eq!(names(&till), ["till"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A server that a test puts in a session of its own goes with the tests.
    #[cfg(target_os = "linux")]
    #[test]
    fn stopping_the_tests_stops_what_moved_to_a_session_of_its_own() {
        use std::sync::atomic::Ordering;
        let dir = folder("session");
        let cancel = AtomicBool::new(false);
        let run = std::thread::scope(|scope| {
            let run = scope.spawn(|| {
                run_until(
                    &dir,
                    "setsid sleep 300 & echo $! > pid.new; mv pid.new pid; wait",
                    &cancel,
                )
            });
            let until = Instant::now() + Duration::from_secs(60);
            while !dir.join("pid").exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            // It left the group of the tests.
            std::thread::sleep(Duration::from_millis(200));
            cancel.store(true, Ordering::Relaxed);
            run.join().unwrap()
        });
        assert!(run.stopped, "{run:?}");
        let pid = std::fs::read_to_string(dir.join("pid")).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        let stat = Path::new("/proc").join(pid.trim()).join("stat");
        // One that ended may wait there, `Z`, to be forgotten.
        while std::fs::read_to_string(&stat).is_ok_and(|s| !s.contains(") Z ")) {
            let late = Instant::now() >= until;
            if late {
                let _ = process::shell(&format!("kill {}", pid.trim()), &dir)
                    .unwrap()
                    .status();
            }
            assert!(!late, "it still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    fn git(dir: &Path, args: &[&str]) {
        let mut git = vyron_git::command(dir).unwrap();
        git.args(["-c", "user.name=Nora Petit"]);
        git.args(["-c", "user.email=nora@example.com"]);
        let done = git.args(args).output().unwrap();
        assert!(done.status.success(), "{args:?}: {done:?}");
    }

    /// A test fixed in a file that Git does not follow yet: the code is not
    /// the same any more, and nothing passed or failed by chance.
    #[test]
    fn a_file_git_does_not_follow_yet_is_part_of_the_state_of_the_code() {
        let dir = folder("state");
        git(&dir, &["init", "-q"]);
        std::fs::write(dir.join(".gitignore"), "*.log\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "Shop"]);
        let state = || code_state(&dir).unwrap();
        // As it was written before untracked files were read: the runs kept
        // are still compared with it.
        let clean = state();
        assert!(clean.ends_with(":cbf29ce484222325"), "{clean}");
        std::fs::write(dir.join("run.log"), "ignored").unwrap();
        assert_eq!(state(), clean);

        std::fs::write(dir.join("cart.py"), "total = 1").unwrap();
        let broken = state();
        assert_ne!(broken, clean);
        assert_eq!(state(), broken);
        std::fs::write(dir.join("cart.py"), "total = 1 + 1").unwrap();
        let mended = state();
        assert_ne!(mended, broken);
        let run = |state: &str, outcome| Run {
            state: Some(state.to_owned()),
            results: vec![result("total", outcome)],
            ..Run::default()
        };
        let runs = [run(&broken, Outcome::Failed), run(&mended, Outcome::Passed)];
        assert!(!analyse(&runs)[0].flaky);
        // Whatever its name; and seen from a folder of the repository too, as
        // the other changes are.
        std::fs::create_dir(dir.join("server")).unwrap();
        let inside = || code_state(&dir.join("server")).unwrap();
        let before = inside();
        std::fs::write(dir.join("caf\u{e9} and tea.py"), "").unwrap();
        assert_ne!(state(), mended);
        let after = inside();
        assert_ne!(after, before);
        std::fs::write(dir.join("caf\u{e9} and tea.py"), "hot").unwrap();
        assert_ne!(inside(), after);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Code written while the tests ran: they saw one or the other, nobody
    /// knows which.
    #[test]
    fn code_that_changed_during_a_run_says_nothing_of_chance() {
        let dir = folder("moved");
        git(&dir, &["init", "-q"]);
        git(&dir, &["commit", "-q", "--allow-empty", "-m", "Shop"]);
        let still = run_quietly(&dir, "echo test cart::total ... ok");
        assert_eq!(still.state, code_state(&dir));
        assert!(still.state.is_some());
        let moved = run_quietly(&dir, "echo test cart::total ... ok> cart.txt");
        assert_eq!(moved.state, None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_secrets_a_test_said_are_not_kept() {
        let dir = std::env::temp_dir().join(format!("vyron-radar-veil-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Made here: it opens nothing.
        let key = format!("gh{}_{}", 'p', "Zk4T9".repeat(8));
        let failed = |message: String| TestResult {
            suite: "api".into(),
            name: "signs_in".into(),
            outcome: Outcome::Failed,
            ms: None,
            message,
            shots: Vec::new(),
        };
        let run = Run {
            command: format!("API_TOKEN={key} cargo test"),
            tail: format!("could not reach the server with {key}"),
            results: vec![
                failed(format!("left: 401\ntoken: {key}")),
                failed("left: 1\nright: 2".into()),
            ],
            ..Run::default()
        };
        // An older VYRON kept it as it was.
        let history = History::of(&dir, Path::new("/work/shop"));
        let old = serde_json::to_string(&run).unwrap();
        assert!(old.contains(&key));
        std::fs::write(&history.file, format!("{old}\n")).unwrap();
        history.add(&run).unwrap();
        let text = std::fs::read_to_string(&history.file).unwrap();
        assert!(!text.contains(&key), "{text}");
        let runs = history.read().unwrap();
        assert_eq!(runs.len(), 2);
        for kept in &runs {
            // The rest is there, to read what failed.
            let message = &kept.results[0].message;
            assert_eq!(*message, format!("left: 401\ntoken: {DOTS}"));
            assert_eq!(kept.results[1].message, "left: 1\nright: 2");
            // A command with a part missing would not do the same.
            assert_eq!(kept.command_again(), None);
        }
        assert_eq!(runs[0], run.masked());
        assert_eq!(runs[0].masked(), runs[0]);
        let plain = Run {
            command: "cargo test".into(),
            ..Run::default()
        };
        assert_eq!(plain.masked().command_again(), Some("cargo test"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
