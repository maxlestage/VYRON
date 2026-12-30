//! Test Radar with the real tools of tests: what it proposes for a project,
//! what it reads of it, and each of its tests run again alone.
//!
//! `cargo test -p vyron-understand --test real_tools -- --ignored` runs those
//! whose tool is on this computer; `VYRON_TEST_TOOLS=required` wants them all.
//! `VYRON_TEST_PROJECTS` names other folders to try, one per tool, separated
//! as in `PATH`.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use vyron_filesystem::tasks::{self, Group};
use vyron_understand::builds::{self, Asked, Weight};
use vyron_understand::covered::Mark;
use vyron_understand::test_radar::{self, Outcome, Run, TestResult};

fn run(root: &Path, command: &str) -> Run {
    let stop = AtomicBool::new(false);
    test_radar::run(root, command, None, &|| true, &stop, &mut |_| {})
}

fn shown(results: &[TestResult]) -> String {
    let one = |r: &TestResult| format!("{:?} [{}] {}", r.outcome, r.suite, r.name);
    results.iter().map(one).collect::<Vec<_>>().join("\n")
}

/// Runs the tests of a project, each of them again alone, then those that
/// failed: every run says the same. Gives the first one.
fn try_all(root: &Path) -> Run {
    let found = test_radar::suggest(root);
    let command = &found.first().expect("a command").command;
    println!("{}\n  $ {command}", root.display());
    let all = run(root, command);
    println!("{}\n{}", shown(&all.results), all.tail);
    assert!(!all.results.is_empty(), "no test read: {}", all.tail);
    let failed: Vec<&TestResult> = all
        .results
        .iter()
        .filter(|r| r.outcome == Outcome::Failed)
        .collect();
    assert!(!failed.is_empty(), "none failed");
    // One that holds others, or an example of a comment, may have none.
    let placed = |r: &&TestResult| !test_radar::places(&r.message, root).is_empty();
    let said: Vec<&String> = failed.iter().map(|r| &r.message).collect();
    assert!(
        failed.iter().any(placed),
        "no place in the project: {said:?}"
    );
    // Zig has no name for a test.
    if found[0].command.starts_with("zig") {
        return all;
    }
    for asked in all.results.iter().map(|r| vec![r]).chain([failed]) {
        let names: Vec<_> = asked.iter().map(|r| (&*r.suite, &*r.name)).collect();
        let again = test_radar::again(command, root, &names);
        let again = again.unwrap_or_else(|| panic!("no command for {names:?}"));
        println!("  $ {again}");
        let part = run(root, &again);
        for r in &asked {
            let same = part
                .results
                .iter()
                .find(|p| p.suite == r.suite && p.name == r.name);
            assert!(
                same.is_some_and(|same| same.outcome == r.outcome)
                    // Some do not tell of a test that is not to run.
                    || (same.is_none() && r.outcome == Outcome::Skipped),
                "{names:?} said:\n{}\n{}",
                shown(&part.results),
                part.tail
            );
        }
        // Some still tell of the others, as not run.
        let ran = part
            .results
            .iter()
            .filter(|r| r.outcome != Outcome::Skipped)
            .count();
        assert!(
            ran < all.results.len(),
            "all of them ran:\n{}",
            shown(&part.results)
        );
    }
    try_written(root, &all);
    all
}

/// The files of a project, not those of others that it holds.
fn files(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        let name = name.to_string_lossy();
        let others = [
            "node_modules",
            "vendor",
            "v",
            "deps",
            "build",
            "target",
            "bin",
            "obj",
        ];
        if name.starts_with(['.', '_']) || others.contains(&&*name) {
            continue;
        }
        match path.is_dir() {
            true => files(&path, out),
            false => out.push(path),
        }
    }
}

/// Runs each test from where it is written: it is the one that ran, and it
/// ends as it did with the others.
fn try_written(root: &Path, all: &Run) {
    let mut every = Vec::new();
    files(root, &mut every);
    let mut tried = 0;
    for file in every {
        let rel = file.strip_prefix(root).unwrap();
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let tests = test_radar::written(rel, &text);
        if tests.is_empty() {
            continue;
        }
        let command = test_radar::for_file(root, rel, &|_| true)
            .expect("a tool")
            .command;
        for test in tests {
            tried += 1;
            let shown_file = rel.to_string_lossy().replace('\\', "/");
            let suite = test.suite.clone().unwrap_or(shown_file);
            let again = test_radar::again(&command, root, &[(&suite, &test.name)]);
            let again = again.unwrap_or_else(|| panic!("no command for {test:?}"));
            println!("  > {again}");
            let is = |r: &&TestResult| {
                // Playwright says a file from the folder of its tests.
                (r.suite.ends_with(&suite) || suite.ends_with(&r.suite))
                    && r.name.starts_with(test.name.trim_end_matches("()"))
            };
            let before = all.results.iter().find(is);
            let part = run(root, &again);
            assert!(!part.results.is_empty(), "nothing ran:\n{}", part.tail);
            let same = part.results.iter().find(is);
            let skipped = |r: Option<&TestResult>| r.is_none_or(|r| r.outcome == Outcome::Skipped);
            assert!(
                (skipped(before) && skipped(same))
                    || (same.is_some()
                        && (before.is_none()
                            || same.map(|r| r.outcome) == before.map(|r| r.outcome))),
                "{test:?} said:\n{}\n{}",
                shown(&part.results),
                part.tail
            );
        }
    }
    println!("  {tried} tests run from their line");
}

/// A project in a new folder.
struct Project(PathBuf);

impl Project {
    fn with(name: &str, files: &[(&str, &str)]) -> Project {
        let folder = format!("vyron real tools {name} {}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = std::fs::remove_dir_all(&folder);
        for (file, text) in files {
            let file = folder.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        Project(folder)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Whether these programs are here; not being there is a failure when they are
/// asked for.
fn here(programs: &[&str]) -> bool {
    let missing: Vec<_> = programs
        .iter()
        .filter(|p| vyron_core::process::which(p).is_none())
        .collect();
    let required = std::env::var("VYRON_TEST_TOOLS").is_ok_and(|v| v == "required");
    assert!(missing.is_empty() || !required, "missing: {missing:?}");
    if !missing.is_empty() {
        println!("not tried, missing: {missing:?}");
    }
    missing.is_empty()
}

fn names(run: &Run, outcome: Outcome) -> Vec<&str> {
    let of = run.results.iter().filter(|r| r.outcome == outcome);
    let mut names: Vec<&str> = of.map(|r| &*r.name).collect();
    names.sort_unstable();
    names
}

#[test]
#[ignore = "needs Cargo"]
fn cargo() {
    if !here(&["cargo"]) {
        return;
    }
    let project = Project::with(
        "cargo",
        &[
            (
                "Cargo.toml",
                "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[workspace]\n",
            ),
            (
                "src/lib.rs",
                "/// ```\n/// assert_eq!(shop::add(1, 2), 3);\n/// ```\n///\n/// ```\n/// assert_eq!(shop::add(1, 2), 4);\n/// ```\npub fn add(a: i32, b: i32) -> i32 { a + b }\n#[cfg(test)]\nmod tests {\n    #[test] fn adds() { assert_eq!(super::add(1, 2), 3); }\n    #[test] fn adds_more() { assert_eq!(super::add(1, 2), 3); }\n    #[test] #[ignore] fn later() {}\n}\n",
            ),
            (
                "tests/cart.rs",
                "#[test] fn breaks() {\n    assert_eq!(shop::add(1, 2), 4);\n}\n",
            ),
        ],
    );
    let all = try_all(&project.0);
    let passed = ["src/lib.rs - add", "tests::adds", "tests::adds_more"];
    assert_eq!(names(&all, Outcome::Passed), passed);
    let failed = ["breaks", "src/lib.rs - add (2)"];
    assert_eq!(names(&all, Outcome::Failed), failed);
}

#[test]
#[ignore = "needs Go"]
fn go() {
    if !here(&["go"]) {
        return;
    }
    let project = Project::with(
        "go",
        &[
            ("go.mod", "module example.com/shop\n\ngo 1.24\n"),
            (
                "cart/cart_test.go",
                "package cart\n\nimport \"testing\"\n\nfunc TestAdds(t *testing.T) {}\nfunc TestAddsMore(t *testing.T) {}\nfunc TestCases(t *testing.T) {\n	t.Run(\"one two\", func(t *testing.T) {})\n	t.Run(\"three\", func(t *testing.T) { t.Error(\"it is 3\") })\n}\nfunc TestLater(t *testing.T) { t.Skip() }\n",
            ),
        ],
    );
    let all = try_all(&project.0);
    assert_eq!(
        names(&all, Outcome::Failed),
        ["TestCases", "TestCases/three"]
    );
}

#[test]
#[ignore = "needs Python"]
fn unittest() {
    if !here(&["python3"]) {
        return;
    }
    let project = Project::with(
        "unittest",
        &[
            ("tests/__init__.py", "\n"),
            (
                "tests/test_cart.py",
                "import unittest\nclass Cart(unittest.TestCase):\n    def test_adds(self): self.assertEqual(3, 1 + 2)\n    def test_adds_more(self): self.assertEqual(3, 1 + 2)\n    def test_breaks(self):\n        self.assertEqual(4, 1 + 2)\n    @unittest.skip(\"later\")\n    def test_later(self): pass\n",
            ),
        ],
    );
    let all = try_all(&project.0);
    assert_eq!(all.results.len(), 4);
}

#[test]
#[ignore = "needs pytest"]
fn pytest() {
    if !here(&["pytest"]) {
        return;
    }
    let project = Project::with(
        "pytest",
        &[
            ("requirements.txt", "pytest\n"),
            (
                "tests/test_cart.py",
                "import pytest\nclass TestCart:\n    def test_adds(self): assert 1 + 2 == 3\ndef test_breaks(): \n    assert 1 + 2 == 4\n@pytest.mark.parametrize(\"n\", [\"a b\", \"c/d\"])\ndef test_each(n): assert n != \"c/d\"\n@pytest.mark.skip\ndef test_later(): pass\n",
            ),
        ],
    );
    let all = try_all(&project.0);
    assert_eq!(
        names(&all, Outcome::Failed),
        ["test_breaks", "test_each[c/d]"]
    );
}

#[test]
#[ignore = "needs CMake and a compiler of C++"]
fn ctest() {
    if !here(&["cmake", "ctest"]) {
        return;
    }
    let project = Project::with(
        "ctest",
        &[
            (
                "CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.21)\nproject(shop CXX)\nenable_testing()\n\
                 add_executable(shop_test shop_test.cpp)\n\
                 add_test(NAME adds COMMAND shop_test 3)\n\
                 add_test(NAME \"it breaks (at 4)\" COMMAND shop_test 4)\n",
            ),
            (
                "shop_test.cpp",
                "#include <cstdio>\n#include <cstdlib>\nint main(int, char **said) {\n  \
                 if (std::atoi(said[1]) == 1 + 2) return 0;\n  \
                 std::printf(\"%s:%d: it is 3\\n\", __FILE__, __LINE__);\n  return 1;\n}\n",
            ),
        ],
    );
    let all = try_all(&project.0);
    assert_eq!(names(&all, Outcome::Passed), ["adds"]);
    assert_eq!(names(&all, Outcome::Failed), ["it breaks (at 4)"]);
}

#[test]
#[ignore = "needs Node"]
fn node() {
    if !here(&["node"]) {
        return;
    }
    let project = Project::with(
        "node",
        &[
            (
                "package.json",
                r#"{"name": "shop", "scripts": {"test": "node --test"}}"#,
            ),
            (
                "test/cart.test.js",
                "const { test, describe } = require('node:test');\n\
                 const assert = require('node:assert');\n\
                 test('adds', () => assert.equal(3, 1 + 2));\n\
                 describe('cart', () => {\n  \
                 test('breaks (a bit)', () => assert.equal(4, 1 + 2));\n  \
                 test.skip('later', () => {});\n});\n",
            ),
        ],
    );
    let all = try_all(&project.0);
    assert_eq!(names(&all, Outcome::Passed), ["adds"]);
    assert_eq!(names(&all, Outcome::Failed), ["cart breaks (a bit)"]);
    assert_eq!(names(&all, Outcome::Skipped), ["cart later"]);
}

/// Build Center with a project that does not build: each error leads to its
/// line, by its file and its line.
fn try_build(name: &str, command: &str, files: &[(&str, &str)], errors: &[(&str, usize)]) {
    let project = Project::with(name, files);
    let asked = Asked {
        title: name.into(),
        command: command.into(),
        root: project.0.clone(),
        folder: project.0.clone(),
    };
    let stop = AtomicBool::new(false);
    let built = builds::build(&asked, None, &|| true, &stop, &mut |_, _| {});
    let built = built.expect("it starts").expect("it ends");
    println!("  $ {command}\n{:#?}", built.problems);
    assert!(!built.ok() && built.took > 0, "{}", built.tail);
    let wrong = built.problems.iter().filter(|p| p.weight == Weight::Error);
    let mut found = Vec::new();
    for problem in wrong {
        let path = problem.path(&project.0);
        assert!(path.is_some(), "no line for {problem:?}");
        found.push((&*problem.file, problem.line));
    }
    found.sort_unstable();
    assert_eq!(found, errors, "{}", built.tail);
}

#[test]
#[ignore = "needs Cargo"]
fn builds_of_cargo() {
    if here(&["cargo"]) {
        let manifest =
            "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[workspace]\n";
        let files = [
            ("Cargo.toml", manifest),
            ("src/lib.rs", "pub mod till;\npub fn a() -> i32 { \"a\" }\n"),
            ("src/till.rs", "\npub fn b() { missing() }\n"),
        ];
        let errors = [("src/lib.rs", 2), ("src/till.rs", 2)];
        try_build("cargo build", "cargo build", &files, &errors);
    }
}

#[test]
#[ignore = "needs Go"]
fn builds_of_go() {
    if here(&["go"]) {
        let files = [
            ("go.mod", "module shop\n\ngo 1.21\n"),
            ("main.go", "package main\n\nfunc main() {\n\tmissing()\n}\n"),
            (
                "till/till.go",
                "package till\n\nfunc A() int { return \"a\" }\n",
            ),
        ];
        let errors = [("main.go", 4), ("till/till.go", 3)];
        try_build("go build", "go build ./...", &files, &errors);
    }
}

#[test]
#[ignore = "needs CMake and a compiler of C++"]
fn builds_of_cmake() {
    if here(&["cmake"]) {
        let list =
            "cmake_minimum_required(VERSION 3.16)\nproject(shop CXX)\nadd_library(shop till.cpp)\n";
        let files = [
            ("CMakeLists.txt", list),
            ("till.cpp", "int a() {\n  return missing;\n}\n"),
        ];
        let command = "cmake -S . -B build && cmake --build build";
        try_build("cmake build", command, &files, &[("till.cpp", 2)]);
    }
}

#[test]
#[ignore = "needs Ruby, with Rake and Minitest"]
fn minitest() {
    if !here(&["ruby", "rake"]) {
        return;
    }
    let project = Project::with(
        "minitest",
        &[
            (
                "Rakefile",
                "require 'rake/testtask'\nRake::TestTask.new(:test) do |t|\n  \
                 t.pattern = 'test/**/*_test.rb'\nend\n",
            ),
            (
                "test/cart_test.rb",
                "require 'minitest/autorun'\nclass CartTest < Minitest::Test\n  \
                 def test_adds\n    assert_equal 3, 1 + 2\n  end\n  \
                 def test_breaks\n    assert_equal 4, 1 + 2\n  end\n  \
                 def test_later\n    skip 'later'\n  end\nend\n",
            ),
        ],
    );
    let all = try_all(&project.0);
    assert_eq!(names(&all, Outcome::Passed), ["test_adds"]);
    assert_eq!(names(&all, Outcome::Failed), ["test_breaks"]);
    assert_eq!(names(&all, Outcome::Skipped), ["test_later"]);
}

/// Runs the tests of a project, asking for their lines: those that say
/// `tried` ran, and those that say `never` did not.
fn try_lines(root: &Path, command: &str) {
    println!("{}\n  $ {command}", root.display());
    let stop = AtomicBool::new(false);
    let asked = test_radar::run_measured(root, command, None, &|| true, &stop, &mut |_| {});
    let (run, covered) = asked;
    let run = run.unwrap_or_else(|| panic!("they did not run: {covered:?}"));
    println!("{}\n{}", shown(&run.results), run.tail);
    assert!(!run.results.is_empty(), "no test read: {}", run.tail);
    let covered = covered.unwrap_or_else(|lack| panic!("no lines: {lack:?}"));
    let (mut tried, mut never) = (0, 0);
    for (file, lines) in &covered.files {
        let text = std::fs::read_to_string(root.join(file)).unwrap();
        println!("  > {file} {:?}", lines.count());
        for (line, mark) in text.lines().zip(lines.now(&text)) {
            println!("  > {:8} {line}", format!("{mark:?}").replace("None", ""));
            if line.contains("tried") {
                assert_eq!(mark, Some(Mark::Tried), "{file}: {line}");
                tried += 1;
            }
            if line.contains("never") {
                assert_eq!(mark, Some(Mark::Never), "{file}: {line}");
                never += 1;
            }
        }
    }
    assert!(tried > 0 && never > 0, "{tried} and {never} lines");
}

#[test]
#[ignore = "needs Go"]
fn lines_of_go() {
    if !here(&["go"]) {
        return;
    }
    let project = Project::with(
        "lines go",
        &[
            ("server/go.mod", "module example.com/shop\n\ngo 1.24\n"),
            (
                "server/cart/cart.go",
                "package cart\n\nfunc Total(price, count int) int {\n\tif count > 100 {\n\t\tnever := 0\n\t\treturn never\n\t}\n\ttried := price * count\n\treturn tried\n}\n",
            ),
            (
                "server/cart/cart_test.go",
                "package cart\n\nimport \"testing\"\n\nfunc TestTotal(t *testing.T) {\n\tif Total(2, 3) != 6 {\n\t\tt.Error(\"no\")\n\t}\n}\nfunc TestBreaks(t *testing.T) { t.Error(\"no\") }\n",
            ),
        ],
    );
    try_lines(&project.0, "cd server && go test -v ./...");
}

#[test]
#[ignore = "needs CMake and GCC"]
fn lines_of_ctest() {
    // The gcov of the other systems is not that of GCC.
    if !cfg!(target_os = "linux") || !here(&["cmake", "ctest", "gcov"]) {
        return;
    }
    let list = "cmake_minimum_required(VERSION 3.16)\nproject(shop C)\nenable_testing()\n\
                add_library(cart src/cart.c)\nadd_executable(cart_test tests/cart.c)\n\
                target_link_libraries(cart_test cart)\nadd_test(NAME adds COMMAND cart_test)\n";
    let cart = "int total(int price, int count) {\n    if (count > 100) {\n        \
                return 0; /* never */\n    }\n    return price * count; /* tried */\n}\n";
    let test = "int total(int, int);\n\nint main(void) {\n    return total(2, 3) != 6;\n}\n";
    let project = Project::with(
        "lines of cmake",
        &[
            ("till/CMakeLists.txt", list),
            ("till/src/cart.c", cart),
            ("till/tests/cart.c", test),
        ],
    );
    let command = "cd till && cmake -S . -B build && cmake --build build && \
                   ctest --test-dir build --output-on-failure -C Debug --output-junit {reports}/ctest.xml";
    try_lines(&project.0, command);
    // Again: what the first run counted is not told as if it ran now.
    let other = cart.replace("count > 100", "count == 3");
    let other = other
        .replace("never", "x")
        .replace("tried", "never")
        .replace("x */", "tried */");
    std::fs::write(project.0.join("till/src/cart.c"), other).unwrap();
    let test = project.0.join("till/tests/cart.c");
    std::fs::write(
        &test,
        "int total(int, int);\nint main(void) { return total(2, 3); }\n",
    )
    .unwrap();
    try_lines(&project.0, command);
}

#[test]
#[ignore = "needs Node"]
fn lines_of_node() {
    if !here(&["node"]) {
        return;
    }
    let project = Project::with(
        "lines node",
        &[
            (
                "package.json",
                r#"{"name": "shop", "scripts": {"test": "node --test"}}"#,
            ),
            (
                "cart.js",
                "exports.total = (price, count) => {\n  if (count > 100) {\n    const never = 0;\n    return never;\n  }\n  const tried = price * count;\n  return tried;\n};\n",
            ),
            (
                "test/cart.test.js",
                "const { test } = require('node:test');\nconst assert = require('node:assert');\nconst { total } = require('../cart.js');\ntest('totals', () => assert.equal(total(2, 3), 6));\ntest('breaks', () => assert.equal(total(2, 3), 7));\n",
            ),
        ],
    );
    let found = test_radar::suggest(&project.0);
    try_lines(&project.0, &found.first().expect("a command").command);
}

#[test]
#[ignore = "needs the projects of VYRON_TEST_PROJECTS"]
fn lines_of_the_projects_given() {
    let given = std::env::var_os("VYRON_TEST_PROJECTS").unwrap_or_default();
    for folder in std::env::split_paths(&given) {
        let found = test_radar::suggest(&folder);
        try_lines(&folder, &found.first().expect("a command").command);
    }
}

#[test]
#[ignore = "needs a project with Playwright"]
fn playwright() {
    // It needs its package and a browser: the project says where they are.
    let Some(folder) = std::env::var_os("VYRON_TEST_PLAYWRIGHT") else {
        return;
    };
    let all = try_all(Path::new(&folder));
    let failed = all.results.iter().filter(|r| r.outcome == Outcome::Failed);
    let shots: Vec<_> = failed.flat_map(|r| &r.shots).collect();
    assert!(!shots.is_empty(), "no picture");
    assert!(shots.iter().all(|shot| Path::new(shot).is_file()));
}

#[test]
#[ignore = "needs the projects of VYRON_TEST_PROJECTS"]
fn the_projects_given() {
    let given = std::env::var_os("VYRON_TEST_PROJECTS").unwrap_or_default();
    for folder in std::env::split_paths(&given) {
        try_all(&folder);
    }
}

/// Build Center with other projects that do not build: each says at least one
/// error that leads to its line.
#[test]
#[ignore = "needs the projects of VYRON_TEST_BUILDS"]
fn builds_of_the_projects_given() {
    let given = std::env::var_os("VYRON_TEST_BUILDS").unwrap_or_default();
    let mut without = Vec::new();
    for root in std::env::split_paths(&given) {
        let (found, _) = tasks::detect(&root);
        let Some(task) = tasks::default_for(&found, Group::Build) else {
            println!("{}: nothing to build", root.display());
            continue;
        };
        let asked = Asked {
            title: task.title(),
            command: task.line(),
            root: root.clone(),
            folder: root.join(&task.folder),
        };
        let stop = AtomicBool::new(false);
        let built = builds::build(&asked, None, &|| true, &stop, &mut |_, _| {});
        let built = built.expect("it starts").expect("it ends");
        println!(
            "{}\n  $ {} -> {:?}",
            root.display(),
            asked.command,
            built.exit
        );
        for p in &built.problems {
            println!(
                "  {:?} {}:{}:{} {}",
                p.weight, p.file, p.line, p.column, p.message
            );
        }
        let mut errors = built.problems.iter().filter(|p| p.weight == Weight::Error);
        if !built.ok() && !errors.any(|p| p.path(&root).is_some()) {
            without.push(format!("{}\n{}", root.display(), built.tail));
        }
    }
    assert!(without.is_empty(), "no line in:\n{}", without.join("\n"));
}
