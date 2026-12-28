//! bats, which tests the scripts of a shell: how a project runs it, and what
//! it writes.

use crate::test_radar::{Outcome, TestResult};
use regex::Regex;
use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use vyron_core::process::{is_for_windows, which};
use vyron_core::script::quote;

/// The folders where the tests are.
const FOLDERS: [&str; 2] = ["test", "tests"];
/// How deep they are looked for.
const DEEP: usize = 5;
/// How many files and folders are looked at to find them.
const MOST_ENTRIES: usize = 4000;

/// Whether `path` is a file of tests.
fn is_tests(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "bats")
}

/// Whether a folder holds bats itself or what helps it, with tests of its
/// own: they are not those of the project.
fn is_a_tool(name: &str) -> bool {
    name.starts_with("bats")
        || matches!(name, "test_helper" | "node_modules")
        || name.starts_with('.')
}

/// The files of tests in a folder, from `root`, in the order they run; in
/// `deep` levels of folders in it, but not in those of the root. The nearest
/// ones first when there are too many to look at them all.
fn files(root: &Path, folder: &str, deep: usize) -> Vec<String> {
    let mut out = Vec::new();
    let deep = if folder.is_empty() { 0 } else { deep };
    let mut folders = VecDeque::from([(root.join(folder), folder.to_owned(), deep)]);
    let mut left = MOST_ENTRIES;
    'all: while let Some((dir, shown, deep)) = folders.pop_front() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if left == 0 {
                break 'all;
            }
            left -= 1;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let path = entry.path();
            let shown = match &*shown {
                "" => name.clone(),
                _ => format!("{shown}/{name}"),
            };
            // Not through a link, which may lead back above.
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if deep > 0 && !is_a_tool(&name) {
                    folders.push_back((path, shown, deep - 1));
                }
            } else if is_tests(&path) && path.is_file() {
                out.push(shown);
            }
        }
    }
    out.sort();
    out
}

/// The copy of bats the project has, as bats advises.
fn own_copy(root: &Path) -> Option<String> {
    let own = FOLDERS.map(|folder| format!("{folder}/bats/bin/bats"));
    let own = own.iter().find(|own| root.join(own).is_file())?;
    (!is_for_windows()).then(|| format!("./{own}"))
}

/// What starts bats: the copy of the project, else that of the computer.
/// Windows seldom has one: none is better than one that fails.
fn program(root: &Path) -> Option<String> {
    let there = || !is_for_windows() || which("bats").is_some();
    own_copy(root).or_else(|| there().then(|| "bats".to_owned()))
}

/// Whether bats is there to run the tests; `place` says where a program is.
pub fn is_there(root: &Path, place: &dyn Fn(&str) -> Option<PathBuf>) -> bool {
    own_copy(root).is_some() || place("bats").is_some()
}

/// The command that runs every test of a project, when it has some.
pub(crate) fn command(root: &Path) -> Option<String> {
    let (folder, files) = FOLDERS
        .into_iter()
        .chain([""])
        .map(|folder| (folder, files(root, folder, DEEP)))
        .find(|(_, files)| !files.is_empty())?;
    let folders = if folder.is_empty() {
        ".".to_owned()
    } else if !has_tools(&root.join(folder)) {
        format!("-r {folder}")
    } else {
        // `-r` would run the tests of its tools too: each folder by its name.
        let own = files
            .iter()
            .filter_map(|file| Some(file.rsplit_once('/')?.0));
        let own: BTreeSet<&str> = own.collect();
        own.into_iter().map(quote).collect::<Vec<_>>().join(" ")
    };
    Some(format!("{} --timing {folders}", program(root)?))
}

/// Whether a folder of tests holds bats or its tools.
fn has_tools(folder: &Path) -> bool {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .take(MOST_ENTRIES)
        .filter(|entry| entry.file_name().to_str().is_some_and(is_a_tool))
        .any(|entry| entry.path().is_dir())
}

/// Whether a project has tests, where [`command`] looks for them.
pub fn is_tested(root: &Path) -> bool {
    let mut folders = FOLDERS.into_iter().chain([""]);
    folders.any(|folder| has_tests(root, folder))
}

/// Whether a folder of a project holds tests.
pub fn has_tests(root: &Path, folder: &str) -> bool {
    !files(root, folder, DEEP).is_empty()
}

/// The command that runs the tests of one file or of one folder; `quoted` is
/// its name as a shell reads it.
pub fn alone(root: &Path, quoted: &str) -> Option<String> {
    let program = program(root)?;
    Some(format!("{program} --timing -r {quoted}"))
}

/// The file that tests the script `stem`, by its name.
pub fn of_script(root: &Path, stem: &str) -> Option<String> {
    let named = [
        stem.to_owned(),
        format!("test_{stem}"),
        format!("{stem}_test"),
        format!("{stem}.test"),
    ];
    let files = FOLDERS
        .into_iter()
        .chain([""])
        .flat_map(|f| files(root, f, DEEP));
    files.into_iter().find(|file| {
        let own = Path::new(file).file_stem().and_then(|s| s.to_str());
        own.is_some_and(|own| named.iter().any(|name| name == own))
    })
}

// The program of a command, and what follows it.
static COMMAND: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"(?:^|[;&|(])\s*(?:\S*[/\\])?bats\s+([^;&|]*)"));
static WORD: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r#""([^"]+)"|'([^']+)'|(\S+)"#));
static RESULT: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(not )?ok \d+ (.*?)(?: # (skip).*)?$"));
// How many tests come: bats starts.
static PLAN: LazyLock<Regex> = LazyLock::new(|| crate::pattern::fixed(r"^1\.\.\d+$"));
static TIME: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"^(.*) in (\d+)(ms|sec|s)$"));
// Where a test failed.
static PLACE: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r"(file [^,]+), line (\d+)"));
// What ShellCheck says after the tests: `deploy.sh:3:6: warning: … [SC2034]`.
static LINT: LazyLock<Regex> =
    LazyLock::new(|| crate::pattern::fixed(r":\d+: (?:error|warning|note): .*\[SC\d+\]$"));

/// How the line ends that says how many tests bats did not run.
pub const UNFINISHED: &str = " of the tests announced by bats did not run";

/// Whether bats starts with this line, which it writes before any test.
pub fn is_plan(line: &str) -> bool {
    PLAN.is_match(line)
}

/// Reads what bats writes: a test does not say which file it is in.
#[derive(Debug)]
pub(crate) struct Reader {
    /// The tests to come: their file and their name.
    tests: Vec<(String, String)>,
    /// The test that failed last, whose output comes next.
    failed: Option<usize>,
    /// What ShellCheck said when it ran after the tests.
    pub said: Vec<String>,
    /// How many tests bats announced, and how many it told of.
    planned: usize,
    told: usize,
}

impl Reader {
    /// The reader of `command`, run in `root`, when it runs bats.
    pub fn of(command: &str, root: &Path) -> Option<Reader> {
        let words = COMMAND.captures(command)?.get(1)?.as_str();
        let named = WORD
            .captures_iter(words)
            .filter_map(|c| c.iter().skip(1).flatten().next())
            .map(|word| word.as_str())
            .filter(|word| !word.starts_with('-'));
        let deep = match words.split_whitespace().any(|word| word == "-r") {
            true => DEEP,
            false => 0,
        };
        let mut tests = Vec::new();
        for word in named {
            let word = word.trim_start_matches("./").trim_end_matches('/');
            let word = if word == "." { "" } else { word };
            let files = match root.join(word).is_dir() {
                true => files(root, word, deep),
                false => vec![word.to_owned()],
            };
            for file in files {
                let text = std::fs::read_to_string(root.join(&file)).unwrap_or_default();
                let names = text.lines().filter_map(name);
                tests.extend(names.map(|name| (file.clone(), name)));
            }
        }
        Some(Reader {
            tests,
            failed: None,
            said: Vec::new(),
            planned: 0,
            told: 0,
        })
    }

    /// Says how many tests did not run, when bats died before them: another
    /// program may end the command after it, and hide its exit code.
    pub fn unfinished(&self) -> Option<String> {
        let missing = self.planned.saturating_sub(self.told);
        (missing > 0).then(|| format!("{missing}{UNFINISHED}"))
    }

    /// Reads one line; false when bats does not write such a line: another
    /// runner of the same command may.
    pub fn line(&mut self, line: &str, results: &mut Vec<TestResult>) -> bool {
        if let Some(c) = RESULT.captures(line) {
            self.told += 1;
            let outcome = match (c.get(1), c.get(3)) {
                (Some(_), _) => Outcome::Failed,
                (None, Some(_)) => Outcome::Skipped,
                _ => Outcome::Passed,
            };
            let (name, ms) = match TIME.captures(&c[2]) {
                Some(time) => {
                    let unit = if &time[3] == "ms" { 1 } else { 1000 };
                    let ms = time[2].parse::<u64>().ok();
                    (time[1].to_owned(), ms.map(|ms| ms.saturating_mul(unit)))
                }
                None => (c[2].to_owned(), None),
            };
            // They run in the order of the files.
            let at = self.tests.iter().position(|(_, test)| *test == name);
            let suite = at.map_or_else(String::new, |at| self.tests.remove(at).0);
            self.failed = (outcome == Outcome::Failed).then_some(results.len());
            results.push(TestResult {
                suite,
                name,
                outcome,
                ms,
                message: String::new(),
                shots: Vec::new(),
            });
        } else if let Some(said) = line.strip_prefix('#')
            && let Some(result) = self.failed.and_then(|at| results.get_mut(at))
        {
            let said = said.strip_prefix(' ').unwrap_or(said);
            crate::test_radar::keep(&mut result.message, &PLACE.replace(said, "$1:$2"));
        } else if LINT.is_match(line) {
            self.said.push(line.to_owned());
        } else {
            self.failed = None;
            if !is_plan(line) {
                return false;
            }
            let planned = line.trim_start_matches("1..").parse::<usize>();
            self.planned = self.planned.saturating_add(planned.unwrap_or_default());
        }
        true
    }
}

/// The name of the test a line starts: `@test "adds two" {`.
fn name(line: &str) -> Option<String> {
    let rest = line.trim_start().strip_prefix("@test")?;
    let named = rest[..rest.rfind('{')?].trim();
    // The body may be on the same line.
    let quote = named.chars().next().filter(|c| "\"'".contains(*c));
    let Some(quote) = quote else {
        return Some(named.to_owned());
    };
    let mut name = String::new();
    let mut chars = named[1..].chars();
    while let Some(c) = chars.next() {
        match c {
            c if c == quote => return Some(name),
            '\\' if quote == '"' => name.extend(chars.next()),
            c => name.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_radar;

    fn folder(name: &str, files: &[&str]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-bats-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for file in files {
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "@test \"total\" { true; }\n").unwrap();
        }
        dir
    }

    /// It announces its tests first: those missing at the end did not run.
    #[test]
    fn the_tests_announced_that_did_not_run_are_counted() {
        let dir = folder("missing", &["tests/a.bats"]);
        let said = |lines: &[&str]| {
            let mut reader = test_radar::Reader::of("bats --timing -r tests", &dir);
            lines.iter().for_each(|line| reader.line(line));
            reader.finish().1
        };
        let missing = "2 of the tests announced by bats did not run";
        assert_eq!(said(&["1..3", "ok 1 total in 2ms"]), missing);
        assert_eq!(
            said(&["1..2", "bats: died"]),
            format!("1..2\nbats: died\n{missing}")
        );
        assert_eq!(said(&["1..2", "ok 1 a", "not ok 2 b"]), "");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Looked for as Test Radar opens, before the folder is trusted: links
    /// that lead back above, each to all the others, would never end.
    #[cfg(unix)]
    #[test]
    fn links_are_not_followed_to_find_tests() {
        let dir = folder("links", &["tests/deep/a.bats", "b.bats"]);
        for n in 0..40 {
            std::os::unix::fs::symlink(".", dir.join(format!("tests/l{n}"))).unwrap();
        }
        // A file of tests may be a link.
        std::os::unix::fs::symlink("../b.bats", dir.join("tests/c.bats")).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let root = dir.clone();
        std::thread::spawn(move || {
            tx.send((test_radar::suggest(&root), files(&root, "tests", DEEP)))
        });
        let found = rx.recv_timeout(std::time::Duration::from_secs(20));
        let (commands, files) = found.expect("it ends");
        assert_eq!(commands[0].command, "bats --timing -r tests");
        assert_eq!(files, ["tests/c.bats", "tests/deep/a.bats"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A folder of thousands of files is not read whole.
    #[test]
    fn a_folder_without_end_is_not_read_whole() {
        let dir = folder("many", &[]);
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        for n in 0..MOST_ENTRIES + 50 {
            std::fs::write(dir.join(format!("tests/{n}.bats")), "").unwrap();
        }
        assert_eq!(files(&dir, "tests", DEEP).len(), MOST_ENTRIES);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_of_tests_is_named_whatever_its_name() {
        let all = [
            "tests/bats/bin/bats",
            "tests/two words/a.bats",
            "tests/$(id)/a.bats",
            "tests/unit/a.bats",
        ];
        let command = |files: &[&str]| {
            let dir = folder("names", files);
            let found = super::command(&dir);
            let _ = std::fs::remove_dir_all(dir);
            found
        };
        let start = "./tests/bats/bin/bats --timing";
        let two = format!("{start} \"tests/two words\"");
        assert_eq!(command(&all[..2]), Some(two));
        let every = format!("{start} 'tests/$(id)' \"tests/two words\" tests/unit");
        assert_eq!(command(&all), Some(every));
    }

    /// One command may run two runners: the results of both are read.
    #[test]
    fn the_tests_of_another_runner_are_read_too() {
        let read = |command: &str, said: &str| {
            let mut reader = test_radar::Reader::of(command, Path::new("nowhere"));
            said.lines().for_each(|line| reader.line(line));
            let found = reader.finish().0.into_iter();
            found
                .map(|r| (r.name, r.outcome, r.message))
                .collect::<Vec<_>>()
        };
        let result =
            |name: &str, outcome, message: &str| (name.to_owned(), outcome, message.to_owned());
        use Outcome::{Failed, Passed};
        // What a test prints may look like the lines of bats.
        let cargo = "test cart::adds ... ok\ntest cart::pays ... FAILED\n\nfailures:\n\n\
                     ---- cart::pays stdout ----\nok 1 printed\nleft: 1\n\n\nfailures:\n    \
                     cart::pays\n\ntest result: FAILED. 1 passed; 1 failed\n";
        let bats = "1..2\nok 1 one in 2ms\nnot ok 2 two in 3ms\n# `false' failed\n";
        let of_cargo = [
            result("cart::adds", Passed, ""),
            result("cart::pays", Failed, "ok 1 printed\nleft: 1"),
        ];
        let of_bats = [
            result("one", Passed, ""),
            result("two", Failed, "`false' failed"),
        ];
        assert_eq!(
            read(
                "cargo test; bats --timing -r tests",
                &format!("{cargo}{bats}")
            ),
            [of_cargo.clone(), of_bats.clone()].concat()
        );
        assert_eq!(
            read("bats tests; cargo test", &format!("{bats}{cargo}")),
            [of_bats.clone(), of_cargo].concat()
        );
        // The end of another runner's failure is not said: bats starts.
        let pytest = "tests/test_a.py::test_a FAILED [100%]\n\
                      ____ test_a ____\nE  assert 1 == 2\n";
        let both = read("pytest -v; bats tests", &format!("{pytest}{bats}"));
        assert_eq!(both[0], result("test_a", Failed, "E  assert 1 == 2"));
        assert_eq!(both[1..], of_bats);
        let unittest = "test_a (test_a.Cart.test_a) ... FAIL\n";
        let both = read(
            "python -m unittest -v; bats tests",
            &format!("{unittest}{bats}"),
        );
        assert_eq!((both.len(), both[0].1), (3, Failed));
        let go = "--- FAIL: TestPay (0.00s)\n    cart_test.go:3: no\nFAIL\nFAIL\tshop\t0.1s\n";
        let both = read("bats tests && go test -v ./...", &format!("{bats}{go}"));
        assert_eq!(both.len(), 3);
        assert_eq!((both[2].0.as_str(), both[2].1), ("TestPay", Failed));
        let rythme = "  ✓ adds (1 ms)\n  ✗ pays (1 ms)\n";
        let both = read("rythme test; bats tests", &format!("{rythme}{bats}"));
        assert_eq!(both.len(), 4);
        assert_eq!(both[2..], of_bats);
    }
}
