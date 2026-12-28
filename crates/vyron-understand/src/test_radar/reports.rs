//! The reports that the tools of tests write in files, whatever they are
//! written in: the XML of JUnit, that nearly all of them know (Maven, Gradle,
//! CTest, PHPUnit, Swift, Mocha, Node, Bun…), the TRX of .NET, and the JSON of
//! RSpec and of Dart.

use super::again;
use super::{ANSI, MOST_MESSAGE, Outcome, TestResult, shots};
use crate::covered::ask::Plan;
use quick_xml::Reader;
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;
use vyron_core::process::{Room, text_here};
use vyron_core::script::quote;
use vyron_filesystem::exclude::Exclude;

/// What stands, in a command, for the folder where its reports go.
pub(crate) const HERE: &str = "{reports}";
/// The most bytes read in all.
const MOST_BYTES: u64 = 64 * 1024 * 1024;
/// The most files of reports read.
const MOST_FILES: usize = 5_000;
/// How deep the reports of a project are looked for.
const DEPTH: usize = 9;
/// The most files and folders looked at to find them, the nearest first.
const MOST_ENTRIES: usize = 30_000;

/// The report of Playwright.
const OF_PLAYWRIGHT: &str = "playwright.xml";

static PLAYWRIGHT: LazyLock<Regex> = LazyLock::new(|| again::tool("playwright test"));

/// Whether the tool of a command is told in a variable where its report goes.
pub(super) fn names_its_own(command: &str) -> bool {
    let last = command.rsplit("&& ").next().unwrap_or(command);
    PLAYWRIGHT.is_match(last)
}

/// The folder where a command writes its reports. It goes with the run that
/// made it, however that one ends.
pub(super) struct Folder {
    place: PathBuf,
    /// Its name where the command runs.
    name: String,
}

impl Folder {
    /// A new one, when the command asks for it.
    pub fn of(
        command: &str,
        place: PathBuf,
        name: String,
        plan: Option<&Plan>,
    ) -> std::io::Result<Option<Folder>> {
        if !command.contains(HERE) && !names_its_own(command) && plan.is_none() {
            return Ok(None);
        }
        // Not one that somebody else would have prepared.
        std::fs::create_dir(&place)?;
        let folder = Folder { place, name };
        for (name, text) in plan.into_iter().flat_map(|plan| &plan.files) {
            std::fs::write(folder.place.join(name), text)?;
        }
        Ok(Some(folder))
    }

    /// Where it is on this computer.
    pub fn place(&self) -> &Path {
        &self.place
    }

    /// The command, with the name of the folder.
    pub fn put(folder: Option<&Folder>, command: &str) -> String {
        match folder {
            Some(folder) => command.replace(HERE, &quote(&folder.name)),
            None => command.to_owned(),
        }
    }

    /// A variable, with the name of the folder.
    pub fn put_in(&self, value: &str) -> OsString {
        value.replace(HERE, &self.name).into()
    }

    /// What tells Playwright, which has no word for it, to write here; the
    /// second one was that of its older versions.
    pub fn of_playwright(&self) -> [(OsString, Option<OsString>); 2] {
        let file = OsString::from(format!("{}/{OF_PLAYWRIGHT}", self.name));
        [
            "PLAYWRIGHT_JUNIT_OUTPUT_FILE",
            "PLAYWRIGHT_JUNIT_OUTPUT_NAME",
        ]
        .map(|name| (name.into(), Some(file.clone())))
    }

    /// All that was written there.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        walk(&self.place, 6, &mut |path| files.push(path.to_path_buf()));
        files
    }

    /// The tests told there.
    pub fn read(&self, root: &Path, room: Option<&dyn Room>) -> Vec<TestResult> {
        let mut files = Vec::new();
        walk(&self.place, 3, &mut |path| files.push(path.to_path_buf()));
        read_all(files, root, room)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.place);
    }
}

/// The reports there were in the project before the tests: those of another
/// run say nothing of this one.
pub(super) struct Before(HashMap<PathBuf, (Option<SystemTime>, u64)>);

impl Before {
    /// Those of now.
    pub fn of(root: &Path) -> Before {
        Before(in_project(root))
    }

    /// The tests told by the reports written since.
    pub fn read_new(&self, root: &Path, room: Option<&dyn Room>) -> Vec<TestResult> {
        let mut files: Vec<PathBuf> = in_project(root)
            .into_iter()
            .filter(|(path, now)| self.0.get(path) != Some(now))
            .map(|(path, _)| path)
            .collect();
        files.sort();
        read_all(files, root, room)
    }
}

/// Every file of a folder, in `deep` levels, and not through a link: it may
/// lead anywhere.
pub(crate) fn walk(folder: &Path, deep: usize, found: &mut dyn FnMut(&Path)) {
    let mut left = MOST_ENTRIES;
    let mut folders = VecDeque::from([(folder.to_path_buf(), deep)]);
    while let Some((folder, deep)) = folders.pop_front() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if left == 0 {
                return;
            }
            left -= 1;
            let path = entry.path();
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    // What the tools download holds no report of this project.
                    let skipped = name.starts_with('.')
                        || matches!(&*name, "node_modules" | "venv" | "site-packages" | "vendor");
                    if deep > 0 && !skipped {
                        folders.push_back((path, deep - 1));
                    }
                }
                Ok(kind) if kind.is_file() => found(&path),
                _ => {}
            }
        }
    }
}

/// The files of a project that look like reports of tests, by their name or
/// by that of their folder: `target/surefire-reports/TEST-shop.xml`,
/// `build/test-results/test/TEST-shop.xml`, `junit.xml`.
fn in_project(root: &Path) -> HashMap<PathBuf, (Option<SystemTime>, u64)> {
    let mut found = HashMap::new();
    walk(root, DEPTH, &mut |path| {
        let kind = path.extension().and_then(|e| e.to_str());
        if !matches!(kind, Some("xml" | "trx")) || found.len() == MOST_FILES {
            return;
        }
        let shown = path.strip_prefix(root).unwrap_or(path).to_string_lossy();
        let shown = shown.to_lowercase();
        if !["test", "junit", "report"]
            .iter()
            .any(|w| shown.contains(w))
        {
            return;
        }
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            found.insert(path.to_path_buf(), (meta.modified().ok(), meta.len()));
        }
    });
    found
}

/// The tests of several files.
fn read_all(mut files: Vec<PathBuf>, root: &Path, room: Option<&dyn Room>) -> Vec<TestResult> {
    files.sort();
    files.truncate(MOST_FILES);
    let mut left = MOST_BYTES;
    let mut out = Vec::new();
    for file in files {
        let Ok(meta) = std::fs::symlink_metadata(&file) else {
            continue;
        };
        if !meta.is_file() || meta.len() > left {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&file) {
            left -= meta.len().min(left);
            let bytes = text_here(room, bytes);
            // What a test printed there may be no text.
            let mut read = read(&String::from_utf8_lossy(&bytes), root);
            // Its groups are then said as those of the others.
            let pages = file.ends_with(OF_PLAYWRIGHT);
            for r in &mut read {
                if pages {
                    r.name = r.name.replace(" › ", " ");
                }
                let said = std::mem::take(&mut r.shots).concat();
                let named = shots::named(&said, &file, root).into_iter();
                r.shots = named.map(|p| p.to_string_lossy().into_owned()).collect();
            }
            out.extend(read);
        }
    }
    tell_apart(&mut out);
    out
}

/// The tests of one report: what it is, its first characters say.
pub fn read(text: &str, root: &Path) -> Vec<TestResult> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    let mut found = if text.starts_with('<') {
        xml(text, root)
    } else if text.starts_with(r#"{"protocolVersion""#) {
        dart(text, root)
    } else {
        rspec(text)
    };
    for r in &mut found {
        r.message = tidy(&r.message);
    }
    found
}

/// Two tests of the same name (the cases of one, or a class that two projects
/// have) stay two: the second one may be the one that fails.
fn tell_apart(results: &mut [TestResult]) {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for r in results {
        let rank = seen.entry(r.key()).or_default();
        *rank += 1;
        if *rank > 1 {
            r.name = format!("{} ({rank})", r.name);
        }
    }
}

// `UnitTest1.cs:line 11`, of .NET; `test/cart_test.dart 6:7`, of Dart.
static LINE_WORD: LazyLock<Regex> = LazyLock::new(|| crate::pattern::fixed(r"(\.\w+):line (\d+)"));
static DART_PLACE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"(?m)^(\S+\.dart) (\d+):(\d+)"));

/// What a test said, without colours, its places written as elsewhere
/// (`file:line`), and not longer than kept.
fn tidy(said: &str) -> String {
    let said = ANSI.replace_all(said, "");
    let said = LINE_WORD.replace_all(&said, "$1:$2");
    let said = DART_PLACE.replace_all(&said, "$1:$2:$3");
    let mut end = said.len().min(MOST_MESSAGE);
    while !said.is_char_boundary(end) {
        end -= 1;
    }
    let said = said[..end].trim_end();
    said.trim_start_matches(['\n', '\r']).to_owned()
}

/// Seconds, as `0.018` or `1,234.5`.
fn ms(seconds: &str) -> Option<u64> {
    let seconds: f64 = seconds.replace(',', "").parse().ok()?;
    seconds
        .is_finite()
        .then(|| (seconds * 1000.0).round() as u64)
}

/// A path as the project names it: from its root when it is inside.
pub(crate) fn placed(path: &str, root: &Path) -> String {
    let slashed = path.trim_start_matches("./").replace('\\', "/");
    let from = |root: &Path| {
        let root = root.to_string_lossy().replace('\\', "/");
        let inside = slashed.strip_prefix(root.trim_end_matches('/'))?;
        Some(inside.strip_prefix('/')?.to_owned())
    };
    from(root)
        .or_else(|| from(&vyron_core::process::plain(root)))
        .unwrap_or(slashed)
}

/// A test of a report in XML, being read.
#[derive(Default)]
struct Case {
    suite: String,
    name: String,
    outcome: Option<Outcome>,
    ms: Option<u64>,
    /// What tells which class it is of, later in the file (TRX).
    id: String,
    /// Why it failed, in a few words, and at length.
    short: String,
    long: String,
    /// What it printed.
    printed: String,
    /// The part of it that names pictures.
    shots: Vec<String>,
}

impl Case {
    fn done(self) -> TestResult {
        let outcome = self.outcome.unwrap_or(Outcome::Passed);
        let mut message = String::new();
        if outcome == Outcome::Failed {
            let first = self.short.lines().find(|l| !l.trim().is_empty());
            // At length, most tools say the few words again.
            if first.is_some_and(|first| !self.long.contains(first.trim())) {
                message = format!("{}\n", self.short.trim_end());
            }
            message += &self.long;
            // CTest says "Failed" alone; why is in what the test printed.
            if self.long.trim().is_empty() {
                message += &self.printed;
            }
        }
        TestResult {
            suite: self.suite,
            name: self.name,
            outcome,
            ms: self.ms,
            message,
            shots: match outcome {
                Outcome::Failed => self.shots,
                _ => Vec::new(),
            },
        }
    }
}

/// Where the text being read goes.
#[derive(Clone, Copy, PartialEq)]
enum To {
    Nowhere,
    Short,
    Long,
    Printed,
}

/// The attributes of an element, by their names.
fn attributes(element: &BytesStart) -> HashMap<String, String> {
    let read = |a: quick_xml::events::attributes::Attribute| {
        let value = a.normalized_value(XmlVersion::Implicit1_0).ok()?;
        Some((a.key.as_ref().to_owned(), value.into_owned()))
    };
    element.attributes().flatten().filter_map(read).collect()
}

/// The extensions of the files whose tests are named after the file, as Jest
/// and Vitest do, and not after a class.
const NAMED_BY_FILE: [&str; 8] = ["js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx"];

/// The suite and the name of a `testcase`, in the suites around it.
fn named(a: &mut HashMap<String, String>, around: &[String], root: &Path) -> (String, String) {
    let mut take = |name: &str| a.remove(name).unwrap_or_default();
    let (name, file) = (take("name"), take("file"));
    // PHPUnit gives both: the first one as PHP writes it.
    let dotted = take("classname");
    let class = Some(take("class"))
        .filter(|c| !c.is_empty())
        .unwrap_or(dotted);
    let by_file = Path::new(&file)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| NAMED_BY_FILE.contains(&e));
    // Node says `test` for all of them.
    let nothing = class.is_empty() || class == name || class == "test";
    let groups = || {
        let around = around.iter().map(String::as_str);
        let named = around.filter(|s| {
            // What Mocha names all of them.
            !s.is_empty() && *s != "Mocha Tests" && placed(s, root) != placed(&file, root)
        });
        named.collect::<Vec<_>>()
    };
    if by_file {
        // Bun has them around, and the last one first in the class; Mocha has
        // them in the class alone.
        let around = groups().join(" ");
        let group = match around.is_empty() && !nothing {
            true => class,
            false => around,
        };
        let whole = format!("{group} {name}");
        return (placed(&file, root), whole.trim_start().to_owned());
    }
    if class == "test" {
        let whole = format!("{} {name}", groups().join(" "));
        return (String::new(), whole.trim_start().to_owned());
    }
    if nothing {
        return (groups().pop().unwrap_or_default().to_owned(), name);
    }
    (class, name)
}

/// The tests of a report in the XML of JUnit or of .NET (TRX). One that is cut
/// short gives those before.
fn xml(text: &str, root: &Path) -> Vec<TestResult> {
    let mut reader = Reader::from_str(text);
    reader.config_mut().expand_empty_elements = true;
    let mut out: Vec<Case> = Vec::new();
    let mut open: Vec<Case> = Vec::new();
    let mut around: Vec<String> = Vec::new();
    let mut into = To::Nowhere;
    // The classes of the tests of a TRX, by their number.
    let mut classes: HashMap<String, String> = HashMap::new();
    let mut unit = String::new();
    let mut depth = 0;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(e) => {
                let local = e.local_name();
                let tag = local.as_ref().to_owned();
                if depth == 0 && !matches!(&*tag, "testsuites" | "testsuite" | "TestRun") {
                    // Another sort of XML.
                    return Vec::new();
                }
                depth += 1;
                let mut a = attributes(&e);
                let mut take = |name: &str| a.remove(name).unwrap_or_default();
                match &*tag {
                    "testsuite" => {
                        let name = take("name");
                        around.push(if name == "(empty)" {
                            String::new()
                        } else {
                            name
                        });
                    }
                    "testcase" => {
                        let (time, status) = (take("time"), take("status"));
                        let (suite, name) = named(&mut a, &around, root);
                        open.push(Case {
                            suite,
                            name,
                            ms: ms(&time),
                            outcome: match &*status {
                                "disabled" | "notrun" | "skipped" => Some(Outcome::Skipped),
                                "fail" => Some(Outcome::Failed),
                                _ => None,
                            },
                            ..Case::default()
                        });
                    }
                    "failure" | "error" => {
                        if let Some(case) = open.last_mut() {
                            case.outcome = Some(Outcome::Failed);
                            let said = take("message");
                            if !case.short.is_empty() && !said.is_empty() {
                                case.short.push('\n');
                            }
                            case.short += &said;
                            into = To::Long;
                        }
                    }
                    "skipped" => {
                        if let Some(case) = open.last_mut() {
                            case.outcome.get_or_insert(Outcome::Skipped);
                        }
                    }
                    "system-out" | "system-err" if !open.is_empty() => into = To::Printed,
                    "UnitTestResult" => open.push(Case {
                        name: take("testName"),
                        id: take("testId"),
                        ms: clock(&take("duration")),
                        outcome: Some(match &*take("outcome") {
                            "Passed" | "PassedButRunAborted" | "Warning" | "Completed" => {
                                Outcome::Passed
                            }
                            "Failed" | "Error" | "Timeout" | "Aborted" | "" => Outcome::Failed,
                            _ => Outcome::Skipped,
                        }),
                        ..Case::default()
                    }),
                    "Message" if !open.is_empty() => into = To::Short,
                    "StackTrace" if !open.is_empty() => into = To::Long,
                    "StdOut" | "StdErr" if !open.is_empty() => into = To::Printed,
                    "UnitTest" => unit = take("id"),
                    "TestMethod" => {
                        // `Shop.Tests, Version=1.0…` in older ones.
                        let class = take("className");
                        let class = class.split(',').next().unwrap_or_default().to_owned();
                        classes.insert(std::mem::take(&mut unit), class);
                    }
                    _ => {}
                }
            }
            Event::End(e) => {
                depth -= 1;
                match e.local_name().as_ref() {
                    "testcase" | "UnitTestResult" => out.extend(open.pop()),
                    "testsuite" => {
                        around.pop();
                    }
                    "failure" | "error" | "system-out" | "system-err" | "Message"
                    | "StackTrace" | "StdOut" | "StdErr" => into = To::Nowhere,
                    _ => {}
                }
            }
            Event::Text(t) => add(&mut open, into, &t.xml10_content()),
            Event::CData(t) => add(&mut open, into, &t.xml10_content()),
            Event::GeneralRef(r) => {
                let one = r.resolve_char_ref().ok().flatten().map(String::from);
                let name = r.xml10_content();
                // Those of XML alone: none is ever looked for elsewhere.
                let known = quick_xml::escape::resolve_xml_entity(&name);
                add(
                    &mut open,
                    into,
                    &one.or(known.map(str::to_owned)).unwrap_or_default(),
                );
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let class_of = |case: &Case| classes.get(&case.id).cloned();
    let whole = |mut case: Case| {
        if !case.id.is_empty() {
            let guess = || {
                let end = case.name.find('(').unwrap_or(case.name.len());
                let dot = case.name[..end].rfind('.')?;
                Some(case.name[..dot].to_owned())
            };
            case.suite = class_of(&case).or_else(guess).unwrap_or_default();
            let own = case.name.strip_prefix(&case.suite);
            if let Some(own) = own.and_then(|own| own.strip_prefix('.')) {
                case.name = own.to_owned();
            }
        }
        case.done()
    };
    out.into_iter().map(whole).collect()
}

/// Adds a piece of text where it goes.
fn add(open: &mut [Case], into: To, text: &str) {
    let Some(case) = open.last_mut() else {
        return;
    };
    let to = match into {
        To::Nowhere => return,
        To::Short => &mut case.short,
        To::Long => &mut case.long,
        To::Printed => {
            // It may have printed much before.
            if let Some(at) = text.find("[[ATTACHMENT|") {
                case.shots.push(text[at..].to_owned());
            }
            &mut case.printed
        }
    };
    if to.len() < MOST_MESSAGE {
        to.push_str(text);
    }
}

/// How long, as .NET writes it: `00:00:01.2345678`.
fn clock(duration: &str) -> Option<u64> {
    let mut parts = duration.rsplitn(3, ':');
    let seconds: f64 = parts.next()?.parse().ok()?;
    let mut more = parts.map(|p| p.parse::<u64>().unwrap_or(0));
    let minutes = more.next().unwrap_or(0) + 60 * more.next().unwrap_or(0);
    Some(minutes * 60_000 + (seconds * 1000.0).round() as u64)
}

/// The report of RSpec, in JSON.
fn rspec(text: &str) -> Vec<TestResult> {
    let Ok(all) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let examples = all["examples"].as_array().into_iter().flatten();
    let said = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let read = |e: &Value| {
        let mut message = said(&e["exception"]["message"]);
        for line in e["exception"]["backtrace"].as_array().into_iter().flatten() {
            message = format!("{}\n{}", message.trim_end(), said(line));
        }
        TestResult {
            suite: said(&e["file_path"]).trim_start_matches("./").to_owned(),
            name: said(&e["full_description"]),
            outcome: match e["status"].as_str() {
                Some("passed") => Outcome::Passed,
                Some("failed") => Outcome::Failed,
                _ => Outcome::Skipped,
            },
            ms: e["run_time"].as_f64().map(|s| (s * 1000.0).round() as u64),
            message,
            shots: Vec::new(),
        }
    };
    examples.map(read).collect()
}

/// The report of Dart and of Flutter: one event in JSON on each line.
fn dart(text: &str, root: &Path) -> Vec<TestResult> {
    let mut suites: HashMap<u64, String> = HashMap::new();
    let mut tests: HashMap<u64, (TestResult, u64)> = HashMap::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let Ok(e) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let at = e["time"].as_u64().unwrap_or(0);
        let test = e["testID"].as_u64();
        match e["type"].as_str() {
            Some("suite") => {
                let path = e["suite"]["path"].as_str().unwrap_or_default();
                let id = e["suite"]["id"].as_u64().unwrap_or(0);
                suites.insert(id, placed(path, root));
            }
            Some("testStart") => {
                let t = &e["test"];
                let suite = suites.get(&t["suiteID"].as_u64().unwrap_or(0));
                let result = TestResult {
                    suite: suite.cloned().unwrap_or_default(),
                    name: t["name"].as_str().unwrap_or_default().to_owned(),
                    outcome: Outcome::Passed,
                    ms: None,
                    message: String::new(),
                    shots: Vec::new(),
                };
                tests.insert(t["id"].as_u64().unwrap_or(0), (result, at));
            }
            Some("error") => {
                if let Some((result, _)) = test.and_then(|id| tests.get_mut(&id)) {
                    for part in ["error", "stackTrace"] {
                        let part = e[part].as_str().unwrap_or_default();
                        super::keep(&mut result.message, part.trim_end());
                    }
                }
            }
            Some("testDone") => {
                let Some((mut result, from)) = test.and_then(|id| tests.remove(&id)) else {
                    continue;
                };
                if e["hidden"].as_bool() == Some(true) {
                    continue;
                }
                result.outcome = match (e["skipped"].as_bool(), e["result"].as_str()) {
                    (Some(true), _) => Outcome::Skipped,
                    (_, Some("success")) => Outcome::Passed,
                    _ => Outcome::Failed,
                };
                result.ms = Some(at.saturating_sub(from));
                out.push(result);
            }
            _ => {}
        }
    }
    out
}

// Where a test failed, for the tools that write the file without its folder:
// `at shop.CartTest.adds(CartTest.java:12)`, `at CartTests.swift:14:27`.
static ALONE: LazyLock<Regex> = LazyLock::new(|| {
    crate::pattern::fixed(
        r"(?P<before>(?:(?P<of>[\w.$]+)\(|(?:^|\s)))(?P<file>[\w+-]+\.(?:java|kt|kts|groovy|scala|swift)):(?P<line>\d+)",
    )
});

/// The files of those failures, from the root of the project, so that a click
/// or the agent finds them.
pub(super) fn find_files(results: &mut [TestResult], root: &Path) {
    let has = |r: &TestResult| r.outcome == Outcome::Failed && ALONE.is_match(&r.message);
    if !results.iter().any(has) {
        return;
    }
    let never = std::sync::atomic::AtomicBool::new(false);
    let (files, _) = vyron_filesystem::project::list_files(root, &Exclude::default(), &never);
    let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
    for file in files {
        if let Some(name) = file.file_name().map(|n| n.to_string_lossy().into_owned()) {
            let file = file.strip_prefix(root).unwrap_or(&file);
            let file = file.to_string_lossy().replace('\\', "/");
            by_name.entry(name).or_default().push(file);
        }
    }
    for r in results.iter_mut().filter(|r| has(r)) {
        let whole = ALONE.replace_all(&r.message, |c: &regex::Captures| {
            let Some(there) = by_name.get(&c["file"]) else {
                return c[0].to_owned();
            };
            // `shop.CartTest.adds`: the package is a folder, most of the time.
            let of = c.name("of").map_or("", |m| m.as_str());
            let mut package: Vec<&str> = of.split('.').collect();
            package.truncate(package.len().saturating_sub(2));
            let end = format!("{}/{}", package.join("/"), &c["file"]);
            let place = match &there[..] {
                [only] => Some(only),
                several => several.iter().find(|f| f.ends_with(&end)),
            };
            match place {
                Some(place) => format!("{}{place}:{}", &c["before"], &c["line"]),
                None => c[0].to_owned(),
            }
        });
        r.message = whole.into_owned();
    }
}
