//! The log of a job, as a person reads it: without the times, the colours and
//! the marks that GitHub, GitLab, Gitea and Forgejo put in it, and with the
//! files it speaks of led back to the project.

use crate::builds::{Asked, Problem, Weight};
use crate::observatory::strip_ansi;
use crate::pattern::fixed;
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

/// Where a test of Rust stopped; the line after says why.
static PANIC: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^\s*thread '.*' (?:\(\d+\) )?panicked at (.+?):(\d+):(\d+):$"));

/// Where a test of Python stopped, as pytest ends its part.
static PYTEST: LazyLock<Regex> =
    LazyLock::new(|| fixed(r"^(\S.*\.py):(\d+): (\w*(?:Error|Exception|Failed)\b.*)$"));

/// What a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Is {
    /// The title of a part.
    Title,
    /// What was run.
    Command,
    /// Something went wrong.
    Error,
    /// Something to look at.
    Warning,
    /// The rest.
    Said,
}

/// A line of a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// What it is.
    pub is: Is,
    /// Its text.
    pub text: String,
}

/// The marks of GitHub, that Gitea and Forgejo took. The last two are as an
/// action writes them: GitHub reads them before it keeps the log.
const MARKS: [(&str, Is); 8] = [
    ("##[group]", Is::Title),
    ("##[section]", Is::Title),
    ("##[command]", Is::Command),
    ("[command]", Is::Command),
    ("##[error]", Is::Error),
    ("##[warning]", Is::Warning),
    ("##[notice]", Is::Said),
    ("::group::", Is::Title),
];

/// Those that say nothing to a person.
const ENDS: [&str; 2] = ["##[endgroup]", "::endgroup::"];

/// How a line that tells an error begins, in lower case.
const ERRORS: [&str; 5] = ["error:", "error[", "fatal:", "fatal error:", "::error"];

/// Reads a whole log.
pub fn read(log: &str) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for raw in log.trim_start_matches('\u{feff}').split('\n') {
        let raw = without_time(raw);
        let (raw, goes_on) = without_stream(raw);
        // GitLab marks its parts in the line where their title is.
        let titled = raw.contains("section_start:");
        let clean = strip_ansi(raw);
        // A bar that fills is written over itself: only its end is seen.
        let mut parts = clean.split('\r');
        let says = |part: &&str| !is_mark(part) && !part.trim().is_empty();
        let shown = parts.rfind(says).unwrap_or_default();
        let bare = shown.is_empty();
        if ENDS.contains(&shown) || bare && raw.contains("section_") {
            continue;
        }
        if goes_on && let Some(last) = lines.last_mut() {
            last.text.push_str(shown);
            continue;
        }
        lines.push(line(shown, titled));
    }
    for line in &mut lines {
        // Only now: the next one may have gone on after a space.
        line.text.truncate(line.text.trim_end().len());
    }
    while lines.last().is_some_and(|line| line.text.is_empty()) {
        lines.pop();
    }
    lines
}

/// `section_start:1560896352:my_section[collapsed=true]` of GitLab.
fn is_mark(part: &str) -> bool {
    part.starts_with("section_start:") || part.starts_with("section_end:")
}

fn line(text: &str, titled: bool) -> Line {
    for (mark, is) in MARKS {
        if let Some(rest) = text.strip_prefix(mark) {
            let text = rest.to_owned();
            return Line { is, text };
        }
    }
    let start: String = text.trim_start().chars().take(12).collect();
    let start = start.to_lowercase();
    let is = match () {
        _ if titled => Is::Title,
        _ if ERRORS.iter().any(|error| start.starts_with(error)) => Is::Error,
        _ if PANIC.is_match(text) || PYTEST.is_match(text) => Is::Error,
        _ if start.starts_with("warning:") || start.starts_with("::warning") => Is::Warning,
        _ => Is::Said,
    };
    let text = text.to_owned();
    Line { is, text }
}

/// Without `2026-12-28T09:10:33.1841935Z `, that every line begins with.
fn without_time(line: &str) -> &str {
    let b = line.as_bytes();
    let figures = |from: usize, to: usize| b[from..to].iter().all(u8::is_ascii_digit);
    let whole = b.len() >= 20
        && [b[4], b[7], b[10], b[13], b[16]] == *b"--T::"
        && [(0, 4), (5, 7), (8, 10), (11, 13), (14, 16), (17, 19)]
            .iter()
            .all(|(from, to)| figures(*from, *to));
    if !whole {
        return line;
    }
    let rest = line[19..].trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    match rest.strip_prefix('Z') {
        Some(rest) => rest.strip_prefix(' ').unwrap_or(rest),
        None => line,
    }
}

/// Without `00O `, which says where a line of GitLab with its time comes
/// from, and whether it goes on with the one before (`00O+`).
fn without_stream(line: &str) -> (&str, bool) {
    let b = line.as_bytes();
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    if b.len() >= 4 && hex(b[0]) && hex(b[1]) && matches!(b[2], b'O' | b'E') {
        match b[3] {
            b' ' => return (&line[4..], false),
            b'+' => return (&line[4..], true),
            _ => {}
        }
    }
    (line, false)
}

/// The places of the project at `root` this log says are wrong, errors
/// first. `project` is its path on the server, `nora/shop`: the machines
/// there have it in a folder of theirs. It looks for files: not on the
/// thread of the window.
pub fn places(lines: &[Line], project: &str, root: &Path, passed: bool) -> Vec<Problem> {
    let folders = folders(project);
    let mut text = String::new();
    for line in lines {
        // `Error: src/a.ts(3,1)` is said again by the runner.
        let mut said = line.text.clone();
        for folder in &folders {
            if said.contains(folder.as_str()) {
                said = said.replace(folder.as_str(), "");
            }
        }
        text.push_str(&said);
        text.push('\n');
    }
    let asked = Asked {
        title: String::new(),
        command: String::new(),
        root: root.to_path_buf(),
        folder: root.to_path_buf(),
    };
    let exit = if passed { 0 } else { 1 };
    let build = asked.read(&text, Some(exit), Duration::ZERO);
    let mut found = stops(&text);
    found.extend(build.problems);
    for problem in &mut found {
        // A machine under Windows may have written it.
        problem.file = problem.file.replace('\\', "/");
    }
    let mut seen = std::collections::HashSet::new();
    found.retain(|problem| {
        problem.path(root).is_some() && seen.insert((problem.file.clone(), problem.line))
    });
    found
}

/// Where the tests stopped.
fn stops(text: &str) -> Vec<Problem> {
    let mut found = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let (place, column, message) = if let Some(place) = PANIC.captures(line) {
            let column = place[3].parse().unwrap_or(0);
            let why = lines.peek().copied().unwrap_or_default();
            (place, column, why.trim().to_owned())
        } else if let Some(place) = PYTEST.captures(line) {
            let why = place[3].to_owned();
            (place, 0, why)
        } else {
            continue;
        };
        found.push(Problem {
            weight: Weight::Error,
            code: String::new(),
            message,
            file: place[1].to_owned(),
            line: place[2].parse().unwrap_or(0),
            column,
        });
    }
    found
}

/// Where the machines of each service put a project.
fn folders(project: &str) -> Vec<String> {
    let name = project.rsplit('/').next().unwrap_or_default();
    if name.is_empty() {
        return Vec::new();
    }
    vec![
        format!("/home/runner/work/{name}/{name}/"),
        format!("/Users/runner/work/{name}/{name}/"),
        format!("/__w/{name}/{name}/"),
        format!("D:\\a\\{name}\\{name}\\"),
        format!("D:/a/{name}/{name}/"),
        format!("/workspace/{project}/"),
        format!("/builds/{project}/"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(log: &str) -> Vec<(Is, String)> {
        read(log).into_iter().map(|l| (l.is, l.text)).collect()
    }

    fn is(is: Is, text: &str) -> (Is, String) {
        (is, text.to_owned())
    }

    #[test]
    fn a_log_of_github_is_read_without_its_marks() {
        let log = "\u{feff}2026-12-28T09:10:33.1841935Z Current runner version: '2.338.2'\r\n\
            2026-12-28T09:10:33.1875710Z ##[group]Run cargo test\n\
            2026-12-28T09:10:33.1876901Z \u{1b}[36;1mcargo test\u{1b}[0m\n\
            2026-12-28T09:10:33.1877864Z ##[endgroup]\n\
            2026-12-28T09:10:34.0000000Z [command]/usr/bin/git version\n\
            2026-12-28T09:10:34.0000000Z \n\
            2026-12-28T09:10:35.0000000Z \u{1b}[1m\u{1b}[91merror[E0308]\u{1b}[0m: mismatched types\n\
            2026-12-28T09:10:35.0000000Z   --> src/a.rs:3:9\n\
            2026-12-28T09:10:36.0000000Z ##[error]Process completed with exit code 101.\n\n";
        assert_eq!(
            told(log),
            [
                is(Is::Said, "Current runner version: '2.338.2'"),
                is(Is::Title, "Run cargo test"),
                is(Is::Said, "cargo test"),
                is(Is::Command, "/usr/bin/git version"),
                is(Is::Said, ""),
                is(Is::Error, "error[E0308]: mismatched types"),
                is(Is::Said, "  --> src/a.rs:3:9"),
                is(Is::Error, "Process completed with exit code 101."),
            ]
        );
    }

    #[test]
    fn a_log_of_gitlab_is_read_with_its_sections() {
        let log = "\u{1b}[0KRunning with gitlab-runner 19.0.0\u{1b}[0;m\n\
            section_start:1560896352:script\r\u{1b}[0K\u{1b}[36;1mExecuting the script\u{1b}[0;m\n\
            \u{1b}[32;1m$ make\u{1b}[0;m\n\
            10 %\r50 %\r100 %\n\
            section_end:1560896353:script\r\u{1b}[0K\n\
            section_end:1560896353:other\r\u{1b}[0Ksection_start:1560896354:after\r\u{1b}[0KUploading\n\
            \u{1b}[31;1mERROR: Job failed: exit code 1\u{1b}[0;m\n";
        let expected = [
            is(Is::Said, "Running with gitlab-runner 19.0.0"),
            is(Is::Title, "Executing the script"),
            is(Is::Said, "$ make"),
            is(Is::Said, "100 %"),
            is(Is::Title, "Uploading"),
            is(Is::Error, "ERROR: Job failed: exit code 1"),
        ];
        assert_eq!(told(log), expected);
        // With the time of each line, as newer runners write it.
        let timed = "2026-12-28T09:00:00.123456Z 00O $ make\n\
            2026-12-28T09:00:00.223456Z 01E half a \n\
            2026-12-28T09:00:00.323456Z 01E+line\n";
        assert_eq!(
            told(timed),
            [is(Is::Said, "$ make"), is(Is::Said, "half a line")]
        );
    }

    #[test]
    fn what_only_looks_like_a_mark_stays() {
        for text in [
            "2026-12-28 a day",
            "2026-12-28T09:00:00 no zone",
            "00Other",
            "é",
            "2026-12-28T09:00:0é",
        ] {
            assert_eq!(told(text), [is(Is::Said, text)]);
        }
        assert_eq!(told(""), []);
        assert_eq!(told("::group::Build\nx\n::endgroup::\n").len(), 2);
    }

    #[test]
    fn the_places_of_the_machines_there_are_those_of_the_project() {
        let dir = std::env::temp_dir().join(format!("vyron-log-places-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src").join("a.c"), "x\n").unwrap();
        for folder in [
            "/home/runner/work/shop/shop/",
            "/builds/nora/shop/",
            "/workspace/nora/shop/",
            "",
        ] {
            let log = format!(
                "2026-12-28T09:00:00.0Z {folder}src/a.c:3:5: error: expected ';'\n\
                 2026-12-28T09:00:00.0Z /usr/include/b.h:9:1: error: not of the project\n"
            );
            let found = places(&read(&log), "nora/shop", &dir, false);
            assert_eq!(found.len(), 1, "{folder}: {found:?}");
            assert_eq!((&*found[0].file, found[0].line), ("src/a.c", 3));
            assert_eq!(found[0].message, "expected ';'");
        }
        // Where a test stopped, on a machine under Windows too; not in what
        // the project uses, nor outside it.
        let log = "thread 'cart::adds' (12) panicked at src\\a.c:7:9:\n\
            assertion failed: total == 3\n\
            thread 'main' panicked at /rustc/1/library/core/src/option.rs:1:2:\nx\n\
            thread 'main' panicked at src/../../../etc/passwd:1:2:\nx\n\
            src/a.c:7: not a place of pytest\n";
        let found = places(&read(log), "nora/shop", &dir, false);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((&*found[0].file, found[0].line), ("src/a.c", 7));
        assert_eq!(found[0].message, "assertion failed: total == 3");
        assert_eq!(read(log)[0].is, Is::Error);
        std::fs::write(dir.join("test_cart.py"), "x\n").unwrap();
        let log = "E       assert 2 == 3\n\ntest_cart.py:4: AssertionError\n";
        let found = places(&read(log), "nora/shop", &dir, false);
        assert_eq!((found[0].line, &*found[0].message), (4, "AssertionError"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
