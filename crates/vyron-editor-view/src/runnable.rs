//! What VYRON offers to run by itself in Python and in Go, at the end of
//! its line as the code lenses of a server: a program, a test, the tests of
//! a class. Pyright has no lenses, and gopls keeps those of the tests off.
//! They are read from the text, so they are there without a server too.

use crate::lens::shell_line;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use vyron_core::process::unmarked;
use vyron_core::{Language, go as golang, python};
use vyron_lsp::proto::{CodeLens, LensCommand, Position, Range};

/// The command of these lenses, which no server knows.
pub const COMMAND: &str = "vyron.run";

/// Longer texts are left alone: they are written by programs.
const LONGEST: usize = 1 << 20;

/// What a line runs. The name is that of a test; in Python, that of its
/// class comes first: `TestCart::test_total`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runnable {
    /// The program of the file.
    Program,
    /// One test, or one example.
    Test(String),
    /// Every test of a class.
    Tests(String),
    /// One benchmark.
    Benchmark(String),
}

impl Runnable {
    fn arguments(&self) -> Vec<Value> {
        match self {
            Runnable::Program => vec![json!("program")],
            Runnable::Test(name) => vec![json!("test"), json!(name)],
            Runnable::Tests(name) => vec![json!("tests"), json!(name)],
            Runnable::Benchmark(name) => vec![json!("benchmark"), json!(name)],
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

/// Whether `text` is a name in Python and in Go.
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
    matches!(language, Language::Go | Language::Python)
}

/// What the lines of a file run, in their order.
pub fn found(language: Language, file: &Path, text: &str) -> Vec<(usize, Runnable)> {
    if text.len() > LONGEST {
        return Vec::new();
    }
    let stem = file.file_stem().map(|s| s.to_string_lossy());
    let stem = stem.unwrap_or_default();
    match language {
        Language::Go => go(text, stem.ends_with("_test")),
        // The names that pytest reads.
        Language::Python => {
            let tests = stem.starts_with("test_") || stem.ends_with("_test");
            python_lines(text, tests)
        }
        _ => Vec::new(),
    }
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

/// The lenses of what was [`found`], with the words of the person.
pub fn lenses(
    found: Vec<(usize, Runnable)>,
    title: impl Fn(&Runnable) -> &'static str,
) -> Vec<CodeLens> {
    let lens = |(line, runs): (usize, Runnable)| {
        let start = Position { line, character: 0 };
        CodeLens {
            range: Range { start, end: start },
            command: Some(LensCommand {
                title: title(&runs).to_owned(),
                command: COMMAND.to_owned(),
                arguments: runs.arguments(),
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
    let (from, words) = match language {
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
            });
            (folder.to_path_buf(), words)
        }
        Language::Python => {
            let mut words = vec![python::command_for(folder, &project)];
            words.extend(match runs {
                Runnable::Program => own(&[&shown]),
                Runnable::Test(name) | Runnable::Tests(name) | Runnable::Benchmark(name) => {
                    own(&["-m", "pytest", "-v", &format!("{shown}::{name}")])
                }
            });
            (project.to_path_buf(), words)
        }
        _ => return None,
    };
    // Two files never share a terminal: running one would stop the other.
    let title = match runs {
        Runnable::Program => shown,
        Runnable::Test(name) | Runnable::Tests(name) | Runnable::Benchmark(name) => {
            format!("{name} ({shown})")
        }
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
        assert!(!reads(Language::Rust), "its server offers them");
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
    fn a_lens_says_what_it_runs_and_nothing_else_is_typed() {
        let list = lenses(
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
}
