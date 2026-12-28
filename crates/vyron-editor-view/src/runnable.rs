//! What VYRON offers to run by itself, at the end of its line as the code
//! lenses of a server: in Rust, Rythme, Go, Python and Shell, a program, a
//! test, the tests of a class or of a module; in the other languages, the
//! tests that Test Radar knows how to run alone. Pyright has no lenses, and gopls keeps
//! those of the tests off; those of Rust and of Rythme take the place of
//! these. They are read from the text, so they are there without a server too.

use crate::lens::shell_line;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vyron_core::process::unmarked;
use vyron_core::rust::{self, Target};
use vyron_core::{Language, go as golang, python, rythme, script};
use vyron_lsp::proto::{CodeLens, LensCommand, Position, Range, uri};
use vyron_understand::test_radar;

/// The command of these lenses, which no server knows.
pub const COMMAND: &str = "vyron.run";

/// Longer texts are left alone: they are written by programs.
const LONGEST: usize = 1 << 20;

/// What a line runs. The name is that of a test; in Python, that of its
/// class comes first: `TestCart::test_total`; in Rust, that of its module in
/// the file: `tests::total`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runnable {
    /// The program of the file.
    Program,
    /// One test, or one example.
    Test(String),
    /// Every test of a class, of a module, or of the file with no name.
    Tests(String),
    /// One benchmark.
    Benchmark(String),
    /// One test, as its tool names it: its class, or none for its file, and
    /// its name, which may be a sentence.
    Named(Option<String>, String),
}

impl Runnable {
    fn arguments(&self) -> Vec<Value> {
        match self {
            Runnable::Program => vec![json!("program")],
            Runnable::Test(name) => vec![json!("test"), json!(name)],
            Runnable::Tests(name) => vec![json!("tests"), json!(name)],
            Runnable::Benchmark(name) => vec![json!("benchmark"), json!(name)],
            Runnable::Named(suite, name) => vec![json!("named"), json!(suite), json!(name)],
        }
    }

    /// What a lens clicked runs. A server may send one that bears the same
    /// command: only names of the language go to the terminal.
    pub fn of(command: &str, arguments: &[Value]) -> Option<Runnable> {
        if command != COMMAND {
            return None;
        }
        let kind = arguments.first()?.as_str()?;
        if kind == "program" {
            return Some(Runnable::Program);
        }
        // Any words: each is quoted for the shell with what runs it.
        if kind == "named" {
            let suite = arguments.get(1)?.as_str().map(str::to_owned);
            let name = arguments.get(2)?.as_str()?.to_owned();
            return Some(Runnable::Named(suite, name));
        }
        let name = arguments.get(1)?.as_str()?;
        if !name.split("::").all(is_name) {
            return None;
        }
        let name = name.to_owned();
        match kind {
            "test" => Some(Runnable::Test(name)),
            "tests" => Some(Runnable::Tests(name)),
            "benchmark" => Some(Runnable::Benchmark(name)),
            _ => None,
        }
    }
}

/// Whether `text` is a name in Rust, in Python and in Go.
fn is_name(text: &str) -> bool {
    text.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// The name that `text` starts with.
fn name_of(text: &str) -> &str {
    let end = text.find(|c: char| !c.is_alphanumeric() && c != '_');
    &text[..end.unwrap_or(text.len())]
}

/// Whether VYRON finds by itself what a file of this language runs.
pub fn reads(language: Language) -> bool {
    offered_by_server(language)
        || matches!(
            language,
            Language::Go
                | Language::Python
                | Language::Shell
                | Language::Java
                | Language::Kotlin
                | Language::Groovy
                | Language::Scala
                | Language::CSharp
                | Language::Php
                | Language::Ruby
                | Language::Swift
                | Language::JavaScript
                | Language::TypeScript
                | Language::Dart
                | Language::Elixir
        )
}

/// Whether the server of a language offers the same: once it answers, its
/// own lenses are shown, not two for each test.
pub fn offered_by_server(language: Language) -> bool {
    matches!(language, Language::Rust | Language::Rythme)
}

/// What the lines of a file run, in their order.
pub fn found(language: Language, file: &Path, text: &str) -> Vec<(usize, Runnable)> {
    if text.len() > LONGEST {
        return Vec::new();
    }
    let stem = file.file_stem().map(|s| s.to_string_lossy());
    let stem = stem.unwrap_or_default();
    match language {
        Language::Rust => rust_lines(text, file),
        Language::Rythme => rythme_lines(text),
        Language::Go => go(text, stem.ends_with("_test")),
        // The names that pytest reads.
        Language::Python => {
            let tests = stem.starts_with("test_") || stem.ends_with("_test");
            python_lines(text, tests)
        }
        // One without this line is read by another one: nothing runs it.
        Language::Shell => match shell_runner(text) {
            Some(_) => vec![(0, Runnable::Program)],
            None => named(file, text),
        },
        _ => named(file, text),
    }
}

/// The tests that Test Radar finds in a file.
fn named(file: &Path, text: &str) -> Vec<(usize, Runnable)> {
    let tests = test_radar::written(file, text).into_iter();
    tests
        .map(|test| (test.line, Runnable::Named(test.suite, test.name)))
        .collect()
}

/// The test at a line of `file`, a path from the project `root`: its suite
/// and its name, as [`test_radar::again`] takes them.
pub fn test_at(
    language: Language,
    root: &Path,
    file: &Path,
    text: &str,
    line: usize,
) -> Option<(String, String)> {
    let whole = root.join(file);
    let mut tests = found(language, &whole, text);
    tests.retain(|(_, runs)| matches!(runs, Runnable::Test(_) | Runnable::Named(..)));
    let lines: Vec<usize> = tests.iter().map(|(at, _)| *at).collect();
    let (_, runs) = tests.swap_remove(test_radar::around(text, &lines, line)?);
    let slashed = |path: &Path| path.to_string_lossy().replace('\\', "/");
    Some(match runs {
        Runnable::Named(suite, name) => (suite.unwrap_or_else(|| slashed(file)), name),
        Runnable::Test(name) => match language {
            Language::Rust => {
                let place = rust::place(&whole, Some(root))?;
                let mut inside = place.module;
                inside.push(name);
                (place.package, inside.join("::"))
            }
            // Its package, by its folder.
            Language::Go => (slashed(file.parent()?), name),
            _ => (slashed(file), name),
        },
        _ => return None,
    })
}

/// What a script of a shell says runs it.
pub fn shell_runner(text: &str) -> Option<script::Runner<'_>> {
    script::runner(text).filter(|runner| runner.language() == Some(Language::Shell))
}

/// `gofmt` writes every function at the start of its line.
fn go(text: &str, tests: bool) -> Vec<(usize, Runnable)> {
    let mut out = Vec::new();
    let program = text
        .lines()
        .any(|line| line.trim_end() == "package main" || line.starts_with("package main "));
    for (at, line) in text.lines().enumerate() {
        let Some(rest) = line.strip_prefix("func ") else {
            continue;
        };
        let name = name_of(rest);
        if !rest[name.len()..].starts_with('(') {
            continue;
        }
        if !tests {
            if program && name == "main" {
                out.push((at, Runnable::Program));
            }
            continue;
        }
        // `TestMain` prepares the tests; `Testing` is not a test for Go.
        let is = |word: &str| {
            name.strip_prefix(word)
                .is_some_and(|after| !after.starts_with(char::is_lowercase))
        };
        if name == "TestMain" {
            continue;
        }
        if is("Test") || is("Fuzz") || is("Example") {
            out.push((at, Runnable::Test(name.to_owned())));
        } else if is("Benchmark") {
            out.push((at, Runnable::Benchmark(name.to_owned())));
        }
    }
    out
}

/// The functions of Rust that `rustfmt` wrote: a test follows its attribute,
/// `#[test]` or that of a package (`#[tokio::test]`).
fn rust_lines(text: &str, file: &Path) -> Vec<(usize, Runnable)> {
    let place = rust::place(file, None);
    // Cargo does not know the file, or what it is in: nothing runs it.
    let Some(place) = place.filter(|p| p.target != Target::Unknown) else {
        return Vec::new();
    };
    let mut out: Vec<(usize, Runnable)> = Vec::new();
    // The modules a line is in, with how many braces each is in and its line.
    let mut modules: Vec<(String, usize, usize)> = Vec::new();
    let mut with_tests: Vec<(usize, String)> = Vec::new();
    let mut test = false;
    let mut braces = 0usize;
    // A comment or a text may show code, and braces.
    for (at, line) in rust::code(text).lines().enumerate() {
        let around = braces;
        for c in line.chars() {
            match c {
                '{' => braces += 1,
                '}' => braces = braces.saturating_sub(1),
                _ => {}
            }
        }
        modules.retain(|m| m.1 < around.min(braces));
        let mut words = line.trim_start();
        // What it is marked with may be on its line.
        while words.starts_with("#[") {
            test |= rust::is_test_mark(words);
            words = after_mark(words).trim_start();
        }
        for word in ["pub(crate) ", "pub(super) ", "pub ", "async ", "unsafe "] {
            words = words.strip_prefix(word).unwrap_or(words);
        }
        if let Some(rest) = words.strip_prefix("mod ") {
            if rest.trim_end().ends_with('{') {
                modules.push((name_of(rest).to_owned(), around, at));
            }
            continue;
        }
        let Some(rest) = words.strip_prefix("fn ") else {
            continue;
        };
        let name = name_of(rest);
        let owner: Vec<&str> = modules.iter().map(|m| m.0.as_str()).collect();
        if std::mem::take(&mut test) {
            for (i, (_, _, line)) in modules.iter().enumerate() {
                if !with_tests.iter().any(|(known, _)| known == line) {
                    with_tests.push((*line, owner[..=i].join("::")));
                }
            }
            let mut whole = owner;
            whole.push(name);
            let whole = whole.join("::");
            // Not `r#match`, which the terminal would be given cut.
            if whole.split("::").all(is_name) && rest[name.len()..].starts_with('(') {
                out.push((at, Runnable::Test(whole)));
            }
        } else if name == "main"
            && around == 0
            && place.module.is_empty()
            && target_program(&place).is_some()
        {
            out.push((at, Runnable::Program));
        }
    }
    let with_tests = with_tests.into_iter();
    out.extend(with_tests.map(|(at, name)| (at, Runnable::Tests(name))));
    out.sort_by_key(|(at, _)| *at);
    out
}

/// What follows the mark `#[…]` that a line starts with, on this line.
fn after_mark(line: &str) -> &str {
    let mut depth = 0i32;
    for (at, c) in line.char_indices() {
        match c {
            '[' => depth += 1,
            ']' if depth == 1 => return &line[at + 1..],
            ']' => depth -= 1,
            _ => {}
        }
    }
    ""
}

/// The words that have Cargo run the program of a file; none when it is not
/// one: a library, tests.
fn target_program(place: &rust::Place) -> Option<Vec<String>> {
    let words = |option: &str, name: &str| Some(vec![option.to_owned(), name.to_owned()]);
    match &place.target {
        Target::Main => match rust::main_program(&place.folder, &place.package) {
            Some(name) => words("--bin", &name),
            None => Some(Vec::new()),
        },
        Target::Bin(name) => words("--bin", name),
        Target::Example(name) => words("--example", name),
        Target::Test(_) | Target::Bench(_) | Target::Unknown => None,
    }
}

/// The program and the tests of a file of Rythme; that of all its tests
/// comes before that of the first one, as its server has it.
fn rythme_lines(text: &str) -> Vec<(usize, Runnable)> {
    let runs = rythme::runs(text);
    let several = runs.tests.len() > 1;
    let all = runs.tests.first().filter(|_| several);
    let all = all.map(|(at, _)| (*at, Runnable::Tests(String::new())));
    let each = runs.tests.iter();
    let each = each.filter_map(|(at, name)| Some((*at, Runnable::Test(name.clone()?))));
    let program = runs.program.map(|at| (at, Runnable::Program));
    let mut out: Vec<_> = all.into_iter().chain(each).chain(program).collect();
    out.sort_by_key(|(at, _)| *at);
    out
}

/// A class of tests that a line is in.
struct Class {
    /// Its name after those of the classes it is in: `TestCart::TestTotal`.
    name: String,
    indent: usize,
    /// How far its methods and its classes are, once one was met.
    inside: Option<usize>,
    /// pytest reads no class in one of `unittest`.
    cases: bool,
}

fn python_lines(text: &str, tests: bool) -> Vec<(usize, Runnable)> {
    let mut out = Vec::new();
    let mut classes: Vec<Class> = Vec::new();
    for (at, line) in text.lines().enumerate() {
        let code = line.trim_start();
        let indent = line.len() - code.len();
        if indent == 0 {
            let guard = line.strip_prefix("if __name__ ==").map(str::trim_start);
            if guard.is_some_and(|g| g.starts_with("\"__main__\"") || g.starts_with("'__main__'")) {
                out.push((at, Runnable::Program));
            }
        }
        if !tests {
            continue;
        }
        // A line of code no further than the word `class` is after the class.
        if code.starts_with(|c: char| c.is_alphabetic() || c == '@' || c == '_') {
            while classes.last().is_some_and(|class| class.indent >= indent) {
                classes.pop();
            }
        }
        let class = code.strip_prefix("class ");
        let rest = code.strip_prefix("async ").unwrap_or(code);
        let Some(rest) = class.or_else(|| rest.strip_prefix("def ")) else {
            continue;
        };
        let level = match classes.last_mut() {
            None => 0,
            Some(class) => *class.inside.get_or_insert(indent),
        };
        // Else it is in a function, or in a class that is not of tests.
        if indent != level {
            continue;
        }
        let own = name_of(rest);
        let name = match classes.last() {
            Some(owner) => format!("{}::{own}", owner.name),
            None => own.to_owned(),
        };
        if class.is_none() {
            if own.starts_with("test") {
                out.push((at, Runnable::Test(name)));
            }
            continue;
        }
        // Those that pytest reads, and those of `unittest`.
        let cases = rest[own.len()..].contains("TestCase");
        let nowhere = classes.last().is_some_and(|owner| owner.cases);
        if !nowhere && (cases || own.starts_with("Test")) {
            out.push((at, Runnable::Tests(name.clone())));
            classes.push(Class {
                name,
                indent,
                inside: None,
                cases,
            });
        }
    }
    out
}

/// The lenses of what was [`found`] in `file`, with the words of the person.
pub fn lenses(
    language: Language,
    file: &Path,
    found: Vec<(usize, Runnable)>,
    title: impl Fn(&Runnable) -> &'static str,
) -> Vec<CodeLens> {
    let lens = |(line, runs): (usize, Runnable)| {
        let start = Position { line, character: 0 };
        // Those of Rythme are those of its server, run the same way: a test
        // is named by a sentence there.
        let (command, arguments) = match (language, &runs) {
            (Language::Rythme, Runnable::Test(name)) => {
                ("rythme.runTest", vec![json!(uri(file)), json!(name)])
            }
            (Language::Rythme, Runnable::Tests(_)) => ("rythme.testFile", vec![json!(uri(file))]),
            (Language::Rythme, _) => ("rythme.runFile", vec![json!(uri(file))]),
            _ => (COMMAND, runs.arguments()),
        };
        CodeLens {
            range: Range { start, end: start },
            command: Some(LensCommand {
                title: title(&runs).to_owned(),
                command: command.to_owned(),
                arguments,
            }),
            raw: Value::Null,
        }
    };
    found.into_iter().map(lens).collect()
}

/// The title of the terminal and the command line that run it. `text` is that
/// of the file, `project` the folder of its project, `open` the folder that
/// terminals start in; `hidden` says where a program is when the terminal would not
/// find it.
pub fn line(
    runs: &Runnable,
    language: Language,
    file: &Path,
    text: &str,
    project: &Path,
    open: Option<&Path>,
    hidden: impl Fn(&str) -> Option<PathBuf>,
) -> Option<(String, String)> {
    let file = unmarked(file);
    let project = unmarked(project);
    let folder = file.parent()?;
    let slashed = |path: &Path| path.to_string_lossy().replace('\\', "/");
    let shown = slashed(file.strip_prefix(&project).unwrap_or(&file));
    let here = file.file_name()?.to_string_lossy().into_owned();
    let own = |words: &[&str]| words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
    if let Runnable::Named(suite, name) = runs {
        let rel = file.strip_prefix(&project).ok()?;
        let suite = suite.as_deref().unwrap_or(&shown);
        let tool = test_radar::for_file(&project, rel, &|_| true)?;
        let again = test_radar::again(&tool.command, &project, &[(suite, name)])?;
        let title = format!("{name} ({shown})");
        // It goes to the folder of its own project by itself.
        let from = test_radar::folder_of(&tool.command, &project);
        let line = match again.starts_with("cd ") {
            true => again.split_once(" && ")?.1,
            false => &again,
        };
        let line = test_radar::to_read(line);
        let from = Some(from).filter(|from| open.map(unmarked).as_deref() != Some(from.as_path()));
        return Some((title, crate::lens::line_in(from.as_deref(), &line)));
    }
    let (from, words) = match language {
        Language::Rust => {
            let place = rust::place(&file, None)?;
            let cargo = hidden("cargo").map(|cargo| cargo.to_string_lossy().into_owned());
            let mut words = vec![cargo.unwrap_or_else(|| "cargo".to_owned())];
            let inside = |name: &String| {
                let mut whole = place.module.clone();
                whole.push(name.clone());
                whole.join("::")
            };
            if *runs == Runnable::Program {
                words.push("run".to_owned());
                words.extend(target_program(&place)?);
            } else {
                words.push("test".to_owned());
                words.extend(match &place.target {
                    Target::Bin(name) => own(&["--bin", name]),
                    Target::Example(name) => own(&["--example", name]),
                    Target::Test(name) => own(&["--test", name]),
                    Target::Bench(name) => own(&["--bench", name]),
                    Target::Main | Target::Unknown => Vec::new(),
                });
            }
            match runs {
                Runnable::Program => {}
                // One set aside runs too: it is the one asked for.
                Runnable::Test(name) | Runnable::Benchmark(name) => {
                    words.extend(own(&[&inside(name), "--", "--exact", "--include-ignored"]));
                }
                Runnable::Tests(name) => words.push(format!("{}::", inside(name))),
                Runnable::Named(..) => return None,
            }
            // Of this package alone, whatever the project holds.
            (place.folder, words)
        }
        Language::Go => {
            let go = hidden("go").map(|go| go.to_string_lossy().into_owned());
            let mut words = vec![go.unwrap_or_else(|| "go".to_owned())];
            // As the debugger takes it: every file of the folder, or this
            // one alone.
            let what = if golang::has_package(&file, text) {
                "."
            } else {
                &here
            };
            words.extend(match runs {
                Runnable::Program => own(&["run", what]),
                Runnable::Test(name) | Runnable::Tests(name) => {
                    own(&["test", "-v", "-run", &format!("^{name}$"), what])
                }
                Runnable::Benchmark(name) => {
                    own(&["test", "-run", "^$", "-bench", &format!("^{name}$"), what])
                }
                Runnable::Named(..) => return None,
            });
            (folder.to_path_buf(), words)
        }
        Language::Python => {
            // Tests import what they test from the folder of their project,
            // which may be inside the one open.
            let base = match runs {
                Runnable::Program => project.to_path_buf(),
                _ => python::tests_run_in(&file, &project),
            };
            let own_python = python::of_project(folder, &project);
            let mut words = vec![match own_python.filter(|own| !own.starts_with(&base)) {
                // The environment of the whole project.
                Some(own) => own.to_string_lossy().into_owned(),
                None => python::command_for(folder, &base),
            }];
            words.extend(match runs {
                Runnable::Named(..) => return None,
                Runnable::Program => own(&[&shown]),
                Runnable::Test(name) | Runnable::Tests(name) | Runnable::Benchmark(name) => {
                    let shown = slashed(file.strip_prefix(&base).unwrap_or(&file));
                    match python::runner(&base, text) {
                        python::Tests::Pytest => {
                            own(&["-m", "pytest", "-v", &format!("{shown}::{name}")])
                        }
                        python::Tests::Unittest => {
                            let dir = folder.strip_prefix(&base).map(slashed);
                            let dir = dir.unwrap_or_default();
                            python::unittest_words(&base, &dir, Some(&here), Some(name))
                        }
                    }
                }
            });
            (base, words)
        }
        Language::Shell => {
            let runner = shell_runner(text)?;
            let program = runner.program();
            let place = hidden(program).map(|place| place.to_string_lossy().into_owned());
            let mut words = vec![place.unwrap_or_else(|| program.to_owned())];
            words.extend(own(&runner.words[1..]));
            // Else it would be read as an option.
            words.push(match shown.starts_with('-') {
                true => format!("./{shown}"),
                false => shown.clone(),
            });
            (project.to_path_buf(), words)
        }
        _ => return None,
    };
    // Two files never share a terminal: running one would stop the other.
    let title = match runs {
        Runnable::Program => shown,
        Runnable::Test(name)
        | Runnable::Tests(name)
        | Runnable::Benchmark(name)
        | Runnable::Named(_, name) => format!("{name} ({shown})"),
    };
    let from = Some(from).filter(|from| open.map(unmarked).as_deref() != Some(from.as_path()));
    Some((title, shell_line(from.as_deref(), &words)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test(name: &str) -> Runnable {
        Runnable::Test(name.to_owned())
    }

    #[test]
    fn go_offers_its_program_and_its_tests() {
        let main = "package main\n\nfunc main() {\n\thelp()\n}\n\nfunc mainly() {}\n";
        let of = |file: &str, text: &str| found(Language::Go, Path::new(file), text);
        assert_eq!(of("shop/main.go", main), [(2, Runnable::Program)]);
        // Not a program: a package may have a function of this name.
        assert!(of("shop/a.go", "package shop\n\nfunc main() {}\n").is_empty());
        let tests = "package shop\n\nfunc TestMain(m *testing.M) {}\n\
                     func TestTotal(t *testing.T) {\n\tfunc() {}()\n}\n\
                     func Testing(t *testing.T) {}\nfunc Test_é(t *testing.T) {}\n\
                     func helper() {}\nfunc (s *Suite) TestX() {}\n\
                     func BenchmarkTotal(b *testing.B) {}\nfunc FuzzTotal(f *testing.F) {}\n\
                     func ExampleTotal() {}\n";
        assert_eq!(
            of("shop/a_test.go", tests),
            [
                (3, test("TestTotal")),
                (7, test("Test_é")),
                (10, Runnable::Benchmark("BenchmarkTotal".into())),
                (11, test("FuzzTotal")),
                (12, test("ExampleTotal")),
            ]
        );
        assert!(of("shop/a.go", tests).is_empty(), "Go would not run them");
    }

    #[test]
    fn python_offers_its_program_and_its_tests() {
        let of = |file: &str, text: &str| found(Language::Python, Path::new(file), text);
        let tests = "import unittest\n\n\ndef test_one():\n    def test_inside():\n        pass\n\n\n\
                     class TestCart:\n    limit = 3\n\n    @fixture\n    async def test_total(self):\n\
                     # a remark\n        def test_deep():\n            pass\n\n    def helper(self):\n        pass\n\n\n\
                     class Basket(unittest.TestCase):\n    def test_empty(self):\n        pass\n\n\n\
                     class Shop:\n    def test_drive(self):\n        pass\n\n\n\
                     if __name__ == \"__main__\":\n    unittest.main()\n";
        assert_eq!(
            of("tests/test_cart.py", tests),
            [
                (3, test("test_one")),
                (8, Runnable::Tests("TestCart".into())),
                (12, test("TestCart::test_total")),
                (21, Runnable::Tests("Basket".into())),
                (22, test("Basket::test_empty")),
                (31, Runnable::Program),
            ]
        );
        // pytest reads no test in a file of another name.
        assert_eq!(of("cart.py", tests), [(31, Runnable::Program)]);
        assert!(offered_by_server(Language::Rust), "its server has them too");
        assert!(!offered_by_server(Language::Python));
        assert!(!reads(Language::Css));
    }

    #[test]
    fn rust_offers_its_program_and_its_tests() {
        let top = std::env::temp_dir().join(format!("vyron-runnable-rs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("shop/src/bin")).unwrap();
        std::fs::write(top.join("shop/Cargo.toml"), "[package]\nname = \"shop\"\n").unwrap();
        let cart = "fn main() {}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n\
                    \x20   #[test]\n    fn total() {\n        let code = r#\"\n}\n#[test]\nfn no() {}\n\"#;\n    }\n\n\
                    \x20   #[tokio::test(start_paused = true)]\n    #[ignore]\n    async fn waits() {}\n\n\
                    \x20   mod deep {\n        #[test]\n        fn r#match() {}\n        fn helper() {}\n    }\n}\n\n\
                    #[test]\nfn alone() {}\n";
        let of = |file: &str, text: &str| found(Language::Rust, &top.join(file), text);
        let tests = |name: &str| Runnable::Tests(name.to_owned());
        let expected = [
            (3, tests("tests")),
            (7, test("tests::total")),
            (17, test("tests::waits")),
            (19, tests("tests::deep")),
            (27, test("alone")),
        ];
        assert_eq!(of("shop/src/cart.rs", cart), expected);
        assert_eq!(of("shop/src/main.rs", cart)[0], (0, Runnable::Program));
        assert_eq!(of("shop/build.rs", cart), [], "Cargo runs it itself");
        assert_eq!(of("alone.rs", cart), [], "Cargo does not know it");

        let run = |runs: &Runnable, file: &str| {
            let (file, open) = (top.join(file), Some(top.as_path()));
            line(runs, Language::Rust, &file, cart, &top, open, |_| None).unwrap()
        };
        let cd = shell_line(Some(&top.join("shop")), &[]);
        let (title, command) = run(&test("tests::total"), "shop/src/cart.rs");
        assert_eq!(title, "tests::total (shop/src/cart.rs)");
        let whole = "cargo test cart::tests::total -- --exact --include-ignored";
        assert_eq!(command, format!("{cd}{whole}"));
        let of = |runs: &Runnable, file: &str| run(runs, file).1.split_off(cd.len());
        assert_eq!(
            of(&tests("tests"), "shop/src/cart.rs"),
            "cargo test cart::tests::"
        );
        assert_eq!(
            of(&test("alone"), "shop/tests/buy.rs"),
            "cargo test --test buy alone -- --exact --include-ignored"
        );
        let program = &Runnable::Program;
        assert_eq!(of(program, "shop/src/main.rs"), "cargo run --bin shop");
        assert_eq!(of(program, "shop/src/bin/till.rs"), "cargo run --bin till");
        assert_eq!(of(program, "shop/examples/a.rs"), "cargo run --example a");
        std::fs::remove_dir_all(&top).unwrap();
    }

    /// Code in a comment or in a text is not code, whatever its braces.
    #[test]
    fn rust_offers_nothing_of_a_comment_nor_of_a_text() {
        let top = std::env::temp_dir().join(format!("vyron-runnable-txt-{}", std::process::id()));
        std::fs::create_dir_all(top.join("src")).unwrap();
        std::fs::write(top.join("Cargo.toml"), "[package]\nname = \"shop\"\n").unwrap();
        let text = r####"/* before
/* deep */
#[test]
fn in_a_comment() {}
fn main() {}
*/
fn main() {}

#[cfg(test)]
mod tests {
    const PLAIN: &str = "
}
#[test]
fn in_a_text() {}
fn main() {}
\"}";
    const RAW: &str = r"\
}
#[test]
fn in_a_raw_text() {}
";
    const DEEP: &str = r##"
}"#
#[test]
fn in_a_deep_text() {}
"##;
    const BRACES: [char; 3] = ['}', '\'', '"'];

    #[test] fn short<'a>() {}
    fn helper() {}

    #[test]
    #[should_panic(expected = "]")]
    fn after() {}
}

#[test]
fn alone() {}
"####;
        let line = |code: &str| text.lines().position(|l| l.trim() == code).unwrap();
        let found = found(Language::Rust, &top.join("src/main.rs"), text);
        std::fs::remove_dir_all(&top).unwrap();
        assert_eq!(
            found,
            [
                (6, Runnable::Program),
                (line("mod tests {"), Runnable::Tests("tests".into())),
                (line("fn after() {}"), test("tests::after")),
                (line("fn alone() {}"), test("alone")),
            ]
        );
    }

    #[test]
    fn a_rust_test_on_one_line_has_its_own_click() {
        let top = std::env::temp_dir().join(format!("vyron-runnable-one-{}", std::process::id()));
        std::fs::create_dir_all(top.join("src")).unwrap();
        std::fs::write(top.join("Cargo.toml"), "[package]\nname = \"shop\"\n").unwrap();
        let text = "#[cfg(test)] mod tests {\n    #[test] #[ignore] fn short() {}\n    fn helper() {}\n}\n";
        let found = found(Language::Rust, &top.join("src/lib.rs"), text);
        std::fs::remove_dir_all(&top).unwrap();
        let wanted = [
            (0, Runnable::Tests("tests".into())),
            (1, test("tests::short")),
        ];
        assert_eq!(found, wanted);
    }

    /// A project in a folder of the one open: its tests import from there.
    #[test]
    fn the_tests_of_a_python_subproject_run_from_its_folder() {
        let top = std::env::temp_dir().join(format!("vyron-runnable-sub-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("stock/tests")).unwrap();
        std::fs::write(top.join("stock/pyproject.toml"), "").unwrap();
        let cases = "import unittest\nclass Cart(unittest.TestCase):\n    def test_a(self): pass\n";
        let file = top.join("stock/tests/test_cart.py");
        std::fs::write(&file, cases).unwrap();
        let run = || {
            let (runs, open) = (test("Cart::test_a"), Some(top.as_path()));
            line(&runs, Language::Python, &file, cases, &top, open, |_| None).unwrap()
        };
        let cd = shell_line(Some(&top.join("stock")), &[]);
        let words = "-m unittest discover -v -s tests -p test_cart.py -k '*.Cart.test_a'";
        let (title, command) = run();
        assert_eq!(title, "Cart::test_a (stock/tests/test_cart.py)");
        assert!(
            command.starts_with(&cd) && command.ends_with(words),
            "{command}"
        );
        // The environment of the whole project serves its folders.
        let own = python::python_in(&top.join(".venv"));
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(&own, "").unwrap();
        assert!(run().1.contains(&*own.to_string_lossy()), "{}", run().1);
        std::fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn rythme_offers_its_program_and_its_tests() {
        let of = |text: &str| found(Language::Rythme, Path::new("cart.ry"), text);
        let text = "# print(1)\nuse shop/price\nlimit = 3\nfn total(cart) = sum(cart)\n\
                    add(a b) = a + b\ndoc = \"\"\"\nprint(2)\n\"\"\"\n\
                    test \"an empty cart\" = assert_eq(total([]) 0)\n\
                    test \"it is \\\"free\\\"\"\n  assert(true)\nend\n\
                    print(total([1]) == 1)\nprint(2)\n";
        assert_eq!(
            of(text),
            [
                (8, Runnable::Tests(String::new())),
                (8, test("an empty cart")),
                (9, test("it is \"free\"")),
                (12, Runnable::Program),
            ]
        );
        assert_eq!(of("fn total(cart) = sum(cart)\n"), [], "nothing runs");
        let file = std::env::temp_dir().join("cart.ry");
        let commands: Vec<_> = lenses(Language::Rythme, &file, of(text), |_| "Run")
            .into_iter()
            .map(|l| l.command.unwrap())
            .collect();
        let words = |at: usize| {
            let c: &LensCommand = &commands[at];
            vyron_lsp::proto::rythme_runnable(&c.command, &c.arguments).unwrap()
        };
        assert_eq!(words(0).len(), 3, "the whole file");
        assert_eq!(words(1)[3..], ["--filter", "an empty cart"]);
        assert_eq!(words(3).len(), 2);
    }

    /// The names are those that pytest gives, checked with pytest 9.1.1.
    #[test]
    fn a_class_of_tests_in_another_one_is_named_after_it() {
        let text = "class TestCart(\n    Base,\n):\n    class TestTotal:\n        class TestTax:\n\
                    \x20           def test_none(self):\n                pass\n\n\
                    \x20       def test_empty(self):\n            pass\n\n\
                    \x20   class Helper:\n        def test_not(self):\n            pass\n\n\
                    \x20   def test_add(self):\n        class TestInside:\n\
                    \x20           def test_not(self):\n                pass\n\n\
                    class Basket(TestCase):\n    class TestIn:\n        def test_not(self):\n\
                    \x20           pass\n\n    def test_basket(self):\n        pass\n\n\
                    if True:\n    def test_not():\n        pass\n\n\
                    def test_last():\n    pass\n";
        let tests = |name: &str| Runnable::Tests(name.to_owned());
        let found = found(Language::Python, Path::new("test_cart.py"), text);
        let runs: Vec<Runnable> = found.into_iter().map(|(_, runs)| runs).collect();
        assert_eq!(
            runs,
            [
                tests("TestCart"),
                tests("TestCart::TestTotal"),
                tests("TestCart::TestTotal::TestTax"),
                test("TestCart::TestTotal::TestTax::test_none"),
                test("TestCart::TestTotal::test_empty"),
                test("TestCart::test_add"),
                tests("Basket"),
                test("Basket::test_basket"),
                test("test_last"),
            ]
        );
        let inner = runs[4].clone();
        let args = inner.arguments();
        assert_eq!(Runnable::of(COMMAND, &args), Some(inner));
    }

    #[test]
    fn each_runs_from_the_folder_its_tool_wants() {
        let top = std::env::temp_dir().join(format!("vyron-runnable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("shop/cart")).unwrap();
        std::fs::write(top.join("shop/go.mod"), "module shop\n").unwrap();
        let run = |runs: &Runnable, language, file: &str| {
            let open = Some(top.as_path());
            let file = top.join(file);
            line(runs, language, &file, "package shop\n", &top, open, |_| {
                None
            })
            .unwrap()
        };
        let cd = |dir: &str| shell_line(Some(&top.join(dir)), &[]);
        let (title, command) = run(&test("TestTotal"), Language::Go, "shop/cart/a_test.go");
        assert_eq!(title, "TestTotal (shop/cart/a_test.go)");
        let expected = format!("{}go test -v -run '^TestTotal$' .", cd("shop/cart"));
        assert_eq!(command, expected);
        let of = |runs: &Runnable, language, file: &str| run(runs, language, file).1;
        assert_eq!(
            of(&Runnable::Program, Language::Go, "shop/main.go"),
            format!("{}go run .", cd("shop"))
        );
        // A file alone, in the folder that is open.
        assert_eq!(
            of(&Runnable::Program, Language::Go, "try.go"),
            "go run try.go"
        );
        let bench = Runnable::Benchmark("BenchmarkTotal".into());
        assert!(
            of(&bench, Language::Go, "shop/a_test.go")
                .ends_with("go test -run '^$' -bench '^BenchmarkTotal$' .")
        );

        // Its tests too: there is no package to name.
        assert_eq!(
            of(&test("TestTry"), Language::Go, "try_test.go"),
            "go test -v -run '^TestTry$' try_test.go"
        );
        assert_eq!(
            of(&bench, Language::Go, "try_test.go"),
            "go test -run '^$' -bench '^BenchmarkTotal$' try_test.go"
        );
        // A file that its folder leaves out, and a folder open that is in
        // the module: the debugger sees them the same way.
        let list = "//go:build ignore\n\npackage main\n";
        let cart = top.join("shop/cart");
        for (text, wanted) in [(list, "go run list.go"), ("package main\n", "go run .")] {
            let file = cart.join("list.go");
            let open = Some(cart.as_path());
            let runs = &Runnable::Program;
            let found = line(runs, Language::Go, &file, text, &cart, open, |_| None);
            assert_eq!(found.unwrap().1, wanted);
        }

        let own = python::python_in(Path::new(".venv"));
        std::fs::create_dir_all(top.join(&own).parent().unwrap()).unwrap();
        std::fs::write(top.join(&own), "").unwrap();
        let own = shell_line(None, &[own.to_string_lossy().into_owned()]);
        assert_eq!(
            of(
                &test("TestCart::test_a"),
                Language::Python,
                "tests/test_a.py"
            ),
            format!("{own} -m pytest -v tests/test_a.py::TestCart::test_a")
        );
        // Without a word of pytest in the project, a class of `unittest`
        // runs with what comes with Python.
        let cases =
            "import unittest\nclass Basket(unittest.TestCase):\n    def test_a(self): pass\n";
        let file = top.join("tests/test_a.py");
        let run_case = || {
            let runs = test("Basket::test_a");
            let open = Some(top.as_path());
            line(&runs, Language::Python, &file, cases, &top, open, |_| None).unwrap()
        };
        let wanted = "-m unittest discover -v -s tests -p test_a.py -k '*.Basket.test_a'";
        assert_eq!(run_case().1, format!("{own} {wanted}"));
        std::fs::write(top.join("requirements.txt"), "pytest\n").unwrap();
        assert!(run_case().1.contains(" -m pytest "));
        std::fs::remove_file(top.join("requirements.txt")).unwrap();
        assert_eq!(
            of(&Runnable::Program, Language::Python, "main.py"),
            format!("{own} main.py")
        );
        // Installed where the terminal does not look.
        let file = top.join("try.go");
        let found = line(
            &Runnable::Program,
            Language::Go,
            &file,
            "package main\n",
            &top,
            Some(&top),
            |p| Some(PathBuf::from(format!("/usr/local/go/bin/{p}"))),
        );
        assert_eq!(found.unwrap().1, "/usr/local/go/bin/go run try.go");
        std::fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn a_script_runs_with_the_program_its_first_line_names() {
        let top = std::env::temp_dir().join(format!("vyron-runnable-sh-{}", std::process::id()));
        let run = |file: &str, text: &str| {
            let file = top.join(file);
            let runs = found(Language::Shell, &file, text);
            if runs.is_empty() {
                return None;
            }
            assert_eq!(runs, [(0, Runnable::Program)], "{text}");
            let open = Some(top.as_path());
            let program = &Runnable::Program;
            line(program, Language::Shell, &file, text, &top, open, |_| None)
        };
        let of = |file: &str, text: &str| run(file, text).map(|(_, line)| line);
        let some = |line: &str| Some(line.to_owned());
        let env = "#!/usr/bin/env bash\necho Nora\n";
        let (title, line) = run("scripts/build.sh", env).unwrap();
        assert_eq!(title, "scripts/build.sh");
        assert_eq!(line, "bash scripts/build.sh");
        assert_eq!(of("run", "#!/usr/bin/env -S zsh -f\n"), some("zsh -f run"));
        // A path that is not on this computer: the program is, elsewhere.
        assert_eq!(of("run", "#!/nora/bin/ksh -e\n"), some("ksh -e run"));
        // The name of a file is a word of the line, never more.
        assert_eq!(of("a b;c.sh", env), some("bash 'a b;c.sh'"));
        assert_eq!(of("$(id).sh", env), some("bash '$(id).sh'"));
        assert_eq!(of("-c", env), some("bash ./-c"));
        // Read by another one, or not a script of a shell.
        for text in [
            "echo Nora\n",
            "",
            "#!/usr/bin/env nora-tool\n",
            "# a\n#!/bin/sh\n",
        ] {
            assert_eq!(of("lib.sh", text), None, "{text}");
        }
        assert!(!offered_by_server(Language::Shell));
    }

    #[cfg(unix)]
    #[test]
    fn a_script_keeps_the_path_of_its_program_when_it_is_there() {
        let top = Path::new("/home/nora/shop");
        let text = "#!/bin/sh -e\n";
        let program = &Runnable::Program;
        let file = top.join("a.sh");
        let found = line(
            program,
            Language::Shell,
            &file,
            text,
            top,
            Some(top),
            |_| None,
        );
        assert_eq!(found.unwrap().1, "/bin/sh -e a.sh");
    }

    #[test]
    fn a_lens_says_what_it_runs_and_nothing_else_is_typed() {
        let list = lenses(
            Language::Python,
            Path::new("test_a.py"),
            vec![(4, test("test_a")), (9, Runnable::Program)],
            |runs| match runs {
                Runnable::Program => "Run",
                _ => "Run the test",
            },
        );
        let command = list[0].command.as_ref().unwrap();
        assert_eq!(list[0].range.start.line, 4);
        assert_eq!(command.title, "Run the test");
        let back = |c: &LensCommand| Runnable::of(&c.command, &c.arguments);
        assert_eq!(back(command), Some(test("test_a")));
        assert_eq!(
            back(list[1].command.as_ref().unwrap()),
            Some(Runnable::Program)
        );
        assert_eq!(Runnable::of("rythme.runFile", &[json!("program")]), None);
        for bad in ["a; rm", "a\rb", "", "a::", "-x"] {
            assert_eq!(Runnable::of(COMMAND, &[json!("test"), json!(bad)]), None);
        }
    }

    fn shop(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let top = std::env::temp_dir().join(format!("vyron-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        for (file, text) in files {
            let file = top.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        top
    }

    /// The languages whose tests Test Radar runs have them at their line too.
    #[test]
    fn a_test_of_any_language_runs_from_its_line() {
        let java = "package shop;\n\nclass CartTest {\n    @Test\n    void adds() {\n    }\n}\n";
        let js = "describe(\"cart\", () => {\n  it(\"has a (b)\", () => {});\n});\n";
        let top = shop(
            "runnable-named",
            &[
                ("till/pom.xml", "<project/>"),
                ("till/src/test/java/shop/CartTest.java", java),
                ("package.json", "{\"devDependencies\": {\"jest\": \"30\"}}"),
                ("test/cart.test.js", js),
            ],
        );
        let run = |language, file: &str, text: &str| {
            let file = top.join(file);
            let found = found(language, &file, text);
            let [(at, runs)] = &found[..] else {
                panic!("{found:?}");
            };
            // What the lens holds is what it runs.
            let list = lenses(language, &file, found.clone(), |_| "Run the test");
            let command = list[0].command.clone().unwrap();
            let back = Runnable::of(&command.command, &command.arguments).unwrap();
            assert_eq!(&back, runs);
            let line = line(&back, language, &file, text, &top, Some(&top), |_| None);
            (*at, line.unwrap())
        };
        let (at, (title, line)) = run(
            Language::Java,
            "till/src/test/java/shop/CartTest.java",
            java,
        );
        assert_eq!(at, 4);
        assert_eq!(title, "adds (till/src/test/java/shop/CartTest.java)");
        let till = top.join("till");
        let from = unmarked(&till);
        assert!(
            line.starts_with("cd ") && line.contains(&*from.to_string_lossy()),
            "{line}"
        );
        let words =
            "; mvn test -fae \"-Dtest=shop.CartTest#adds\" -Dsurefire.failIfNoSpecifiedTests=false";
        assert!(line.ends_with(words), "{line}");
        let (at, (_, line)) = run(Language::JavaScript, "test/cart.test.js", js);
        assert_eq!(at, 1);
        let name = script::quote(r"^(cart has a \(b\))$");
        assert_eq!(
            line,
            format!("npx jest -t {name} --runTestsByPath test/cart.test.js")
        );
        // Nothing runs one of a language that the project does not test.
        let other = Runnable::Named(None, "adds".into());
        let swift = top.join("a.swift");
        let none = super::line(
            &other,
            Language::Swift,
            &swift,
            "",
            &top,
            Some(&top),
            |_| None,
        );
        assert_eq!(none, None);
        std::fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn the_test_at_a_line_is_named_as_its_tool_does() {
        let rust = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn adds() {\n        assert!(true);\n    }\n}\n";
        let go = "package cart\n\nfunc TestAdds(t *testing.T) {\n\tt.Log()\n}\n";
        let python = "class TestCart:\n    def test_adds(self):\n        assert True\n";
        let top = shop(
            "runnable-at",
            &[
                ("Cargo.toml", "[package]\nname = \"shop\"\n"),
                ("src/lib.rs", ""),
                ("src/cart.rs", rust),
            ],
        );
        let at =
            |language, file: &str, text, line| test_at(language, &top, Path::new(file), text, line);
        let is = |suite: &str, name: &str| Some((suite.to_owned(), name.to_owned()));
        // From its mark, its name and its body.
        for line in 2..=5 {
            let test = at(Language::Rust, "src/cart.rs", rust, line);
            assert_eq!(test, is("shop", "cart::tests::adds"), "{line}");
        }
        assert_eq!(at(Language::Rust, "src/cart.rs", rust, 0), None);
        assert_eq!(
            at(Language::Go, "cart/a_test.go", go, 3),
            is("cart", "TestAdds")
        );
        assert_eq!(
            at(Language::Python, "tests/test_cart.py", python, 2),
            is("tests/test_cart.py", "TestCart::test_adds")
        );
        std::fs::remove_dir_all(&top).unwrap();
    }
}
