//! The Python of a project: that of its virtual environment, else that of
//! the computer. The notebooks, the debugger, the tasks and the tests look
//! for it here.
//!
//! An environment is code of the project: what is found here only runs once
//! the folder is trusted.

use crate::process::{Room, find, is_for_elsewhere, is_for_windows, there, which};
use crate::script::quote;
use std::path::{Path, PathBuf};

/// The names a virtual environment has in a project, the most usual first.
const ENVIRONMENTS: [&str; 3] = [".venv", "venv", "env"];

/// Where the Python of an environment is, there or not.
pub fn python_in(environment: &Path) -> PathBuf {
    if is_for_windows() {
        environment.join("Scripts").join("python.exe")
    } else {
        environment.join("bin").join("python")
    }
}

/// The virtual environment nearest to `dir`: in it, or in a folder above
/// it inside `top`. When `dir` is not in `top`, only `dir` is looked at.
/// The environment may be broken: its Python is then not there any more.
pub fn environment_for(dir: &Path, top: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .take_while(|here| *here == dir || here.starts_with(top))
        .find_map(|here| {
            ENVIRONMENTS
                .iter()
                .map(|name| here.join(name))
                // A folder named `env` may be anything: the file says it.
                .find(|e| e.join("pyvenv.cfg").is_file() || python_in(e).is_file())
        })
}

/// What starts Python in a terminal of this system. On Windows, `python3` is
/// often the stub that opens the Store.
pub const COMMAND: &str = if cfg!(windows) { "python" } else { "python3" };

/// The Python of the computer.
pub fn of_computer() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &[COMMAND, "python3", "py"]
    } else {
        &[COMMAND, "python"]
    };
    names.iter().find_map(|name| which(name))
}

/// The Python to run what is in `dir`: that of the first environment that
/// works, in `dir` or above it, then that of the computer.
pub fn python_for(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .flat_map(|here| ENVIRONMENTS.iter().map(move |name| here.join(name)))
        .map(|environment| python_in(&environment))
        .find(|python| python.is_file())
        .or_else(of_computer)
}

/// The Python of the environment of the project that `dir` is in: that of
/// the first one that works, in `dir` or above it inside `top`.
pub fn of_project(dir: &Path, top: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .take_while(|here| here.starts_with(top))
        .flat_map(|here| ENVIRONMENTS.iter().map(move |name| here.join(name)))
        .find(|environment| match there() {
            Some(room) => is_made_in(&*room, environment),
            None => python_in(environment).is_file(),
        })
        .map(|environment| python_in(&environment))
}

/// Whether an environment was made in this place, not on this computer: it
/// wrote down where it is, and its Python leads where only one of the two has
/// one.
fn is_made_in(room: &dyn Room, environment: &Path) -> bool {
    let Some(there) = room.there(environment) else {
        return false;
    };
    let says = std::fs::read_to_string(environment.join("bin").join("activate"));
    let ends = |rest: &str| !rest.starts_with(|c: char| c.is_alphanumeric() || "-_./".contains(c));
    says.is_ok_and(|text| {
        (text.match_indices(&there)).any(|(at, _)| ends(&text[at + there.len()..]))
    })
}

/// What a terminal opened in `top` types to start the Python of `dir`: that
/// of the environment of the project, by its path from `top`, or the name of
/// the one of the computer. pytest and what the project uses are installed in
/// the first one, and often nowhere else.
pub fn command_for(dir: &Path, top: &Path) -> String {
    let own = of_project(dir, top);
    if let Some(own) = own.as_deref().and_then(|own| own.strip_prefix(top).ok()) {
        return as_typed(own);
    }
    if is_for_elsewhere() {
        "python3".to_owned()
    } else if cfg!(windows) || find(COMMAND).is_some() {
        COMMAND.to_owned()
    } else {
        "python".to_owned()
    }
}

/// What a terminal opened in `folder` types to start its Python: like
/// [`command_for`], but the environment may be above, that of the whole
/// project `top`.
pub fn command_in(folder: &Path, top: &Path) -> String {
    let own = of_project(folder, top);
    let shown = own.and_then(|own| match own.strip_prefix(folder) {
        Ok(inside) => Some(inside.to_path_buf()),
        Err(_) => {
            let up = folder.strip_prefix(top).ok()?.components().map(|_| "..");
            Some(up.collect::<PathBuf>().join(own.strip_prefix(top).ok()?))
        }
    });
    // As the system writes it: `cmd` takes `..` for a program before a `/`.
    match shown.map(|path| as_typed(&path)) {
        Some(path) if path.contains(is_strange) => quote(&path),
        Some(path) => path,
        None => command_for(folder, folder),
    }
}

/// A path of the project, as the shell of the command writes it.
fn as_typed(path: &Path) -> String {
    let path = path.to_string_lossy();
    match cfg!(windows) && !is_for_windows() {
        true => path.replace('\\', "/"),
        false => path.into_owned(),
    }
}

/// Whether a shell would not take this letter of a path as it is.
fn is_strange(c: char) -> bool {
    !c.is_ascii_alphanumeric() && !"_-./:\\".contains(c)
}

/// Whether the project in `root` seems to test its Python with pytest, which
/// also runs the tests written for `unittest`.
pub fn is_tested(root: &Path) -> bool {
    let files = [
        "pytest.ini",
        "pyproject.toml",
        "setup.cfg",
        "tox.ini",
        "conftest.py",
    ];
    files.iter().any(|file| root.join(file).exists())
        || std::fs::read_dir(root.join("tests")).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "py"))
        })
}

/// Whether the settings in `dir` say how its tests run.
fn sets_tests(dir: &Path) -> bool {
    let says = |file: &str, table: &str| {
        std::fs::read_to_string(dir.join(file)).is_ok_and(|text| text.contains(table))
    };
    says("pytest.ini", "")
        || says(".pytest.ini", "")
        || says("pyproject.toml", "[tool.pytest")
        || says("setup.cfg", "[tool:pytest]")
        || says("tox.ini", "[pytest]")
}

/// Whether there is a file of tests somewhere in `dir`, the nearest folders
/// looked at first; those of installed packages are not.
fn holds_tests(dir: &Path) -> bool {
    let mut folders = std::collections::VecDeque::from([dir.to_path_buf()]);
    let mut left = MOST_ENTRIES;
    while let Some(folder) = folders.pop_front() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if left == 0 {
                return false;
            }
            left -= 1;
            let path = entry.path();
            // Not through a link, which may lead back above.
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if is_test_file(&path) {
                    return true;
                }
                continue;
            }
            let name = entry.file_name();
            let hidden = name.as_encoded_bytes().starts_with(b".");
            if !hidden && name != "node_modules" && !path.join("pyvenv.cfg").is_file() {
                folders.push_back(path);
            }
        }
    }
    false
}

/// How many files and folders are looked at to know whether a folder has
/// tests.
const MOST_ENTRIES: usize = 4000;

/// The folder (from `top`, empty for `top` itself) from which the tests of
/// the file `rel` run: the nearest one that has settings, and tests or what
/// says how they run: a package may be tested from above. Else the first one
/// from `top` that has tests, as `tests` alone is a part of a project.
pub fn tests_folder<'a>(top: &Path, rel: &'a Path) -> Option<&'a Path> {
    let above = || rel.ancestors().skip(1);
    let own = |dir: &&Path| {
        let dir = top.join(dir);
        let named = ["pyproject.toml", "setup.cfg", "tox.ini"];
        sets_tests(&dir) || named.iter().any(|f| dir.join(f).is_file()) && holds_tests(&dir)
    };
    above()
        .find(own)
        .or_else(|| above().filter(|dir| is_tested(&top.join(dir))).last())
}

/// The folder from which a file of tests runs: that of its project, which
/// may be inside `top`, the folder open; `top` when nothing says it.
pub fn tests_run_in(file: &Path, top: &Path) -> PathBuf {
    let inside = |dir: &&Path| {
        let names = || dir.components().map(|c| c.as_os_str());
        dir.parent().is_some() && !names().any(|n| n == "tests" || n == "test")
    };
    let rel = file.strip_prefix(top).ok();
    rel.and_then(|rel| tests_folder(top, rel))
        .filter(inside)
        .map_or_else(|| top.to_path_buf(), |dir| top.join(dir))
}

/// What runs the tests of a project in Python.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tests {
    /// pytest, a package to install.
    Pytest,
    /// `unittest`, which comes with Python.
    Unittest,
}

/// Whether the name of a file is one that pytest and `unittest` look into.
pub fn is_test_file(file: &Path) -> bool {
    file.extension().is_some_and(|e| e == "py")
        && file
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.starts_with("test_") || s.ends_with("_test"))
}

/// Whether a text has tests: a script may be named as if it had.
pub fn has_tests(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim_start();
        line.starts_with("def test") || line.starts_with("async def test")
    })
}

/// Whether the tests of a text are all of `unittest`: a class of cases, and
/// no test that only pytest reads.
pub fn of_unittest(text: &str) -> bool {
    let code = |line: &str| line.split('#').next().unwrap_or_default().to_owned();
    let mut cases = false;
    for line in text.lines().map(code) {
        let head = line.trim_start();
        let import = head.starts_with("import ") || head.starts_with("from ");
        let alone = line.starts_with("def test") || line.starts_with("async def test");
        if alone || (import && line.contains("pytest")) {
            return false;
        }
        cases |= line.starts_with("class ") && line.contains("TestCase");
    }
    cases
}

/// Whether a project says that it uses pytest: its settings, what it needs,
/// or what is installed in its environment.
fn says_pytest(root: &Path) -> bool {
    let named = [
        "pytest.ini",
        ".pytest.ini",
        "conftest.py",
        "tests/conftest.py",
    ];
    let needs = [
        "pyproject.toml",
        "setup.cfg",
        "setup.py",
        "tox.ini",
        "Pipfile",
        "requirements.txt",
        "requirements-dev.txt",
        "requirements-test.txt",
        "dev-requirements.txt",
        "test-requirements.txt",
    ];
    named.iter().any(|file| root.join(file).is_file())
        || needs.iter().any(|file| {
            std::fs::read_to_string(root.join(file)).is_ok_and(|text| text.contains("pytest"))
        })
        || environment_for(root, root).is_some_and(|environment| {
            // `Lib/site-packages` on Windows, `lib/python3.14/site-packages`
            // elsewhere.
            let has = |lib: &Path| lib.join("site-packages").join("pytest").is_dir();
            has(&environment.join("Lib"))
                || std::fs::read_dir(environment.join("lib"))
                    .is_ok_and(|all| all.flatten().any(|e| has(&e.path())))
        })
}

/// What runs the tests of one file, whose text is given, in the project of
/// `root`. `unittest` only when nothing of the project says pytest and the
/// file does not need it: it comes with Python, pytest may not be there.
pub fn runner(root: &Path, text: &str) -> Tests {
    if of_unittest(text) && !says_pytest(root) {
        Tests::Unittest
    } else {
        Tests::Pytest
    }
}

/// What runs all the tests of the project in `root`, and for `unittest` the
/// folder they are in, from the root (empty for the root itself).
pub fn tests_of(root: &Path) -> (Tests, &'static str) {
    if says_pytest(root) {
        return (Tests::Pytest, "");
    }
    for folder in ["tests", "test", ""] {
        let mut found = false;
        let mut only = true;
        let mut left = MOST_TEST_FILES;
        let deep = if folder.is_empty() { 0 } else { 4 };
        each_test_file(&root.join(folder), deep, &mut left, &mut |file| {
            found = true;
            // `unittest` finds by itself only the names that start so.
            only &= file
                .file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"test"))
                && std::fs::read_to_string(file).is_ok_and(|text| of_unittest(&text));
        });
        if found {
            let runner = if only { Tests::Unittest } else { Tests::Pytest };
            return (runner, if only { folder } else { "" });
        }
    }
    (Tests::Pytest, "")
}

/// How many files of tests are read to know what runs them.
const MOST_TEST_FILES: usize = 200;

fn each_test_file(dir: &Path, deep: usize, left: &mut usize, see: &mut dyn FnMut(&Path)) {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    for path in entries.map(|e| e.path()) {
        if *left == 0 {
            return;
        }
        if path.is_dir() {
            // `unittest` goes in no other folder.
            if deep > 0 && path.join("__init__.py").is_file() {
                each_test_file(&path, deep - 1, left, see);
            }
        } else if is_test_file(&path) {
            *left -= 1;
            see(&path);
        }
    }
}

/// The words after Python that run tests with `unittest`, from the folder
/// `top`: those of the folder `dir` (from `top`, empty for `top` itself), of
/// one of its files, of one class or test of it (`TestCart::test_total`).
/// The folder goes first where Python looks for modules, as the tests expect.
pub fn unittest_words(
    top: &Path,
    dir: &str,
    file: Option<&str>,
    name: Option<&str>,
) -> Vec<String> {
    let start = if dir.is_empty() { "." } else { dir };
    let mut words: Vec<String> = ["-m", "unittest", "discover", "-v", "-s", start]
        .map(str::to_owned)
        .into();
    // Tests in a package are imported by its whole name: from the first
    // folder above that is not one.
    let mut above = Path::new(dir);
    while !above.as_os_str().is_empty() && top.join(above).join("__init__.py").is_file() {
        above = above.parent().unwrap_or(Path::new(""));
    }
    if above != Path::new(dir) {
        let above = above.to_string_lossy().replace('\\', "/");
        words.push("-t".into());
        words.push(if above.is_empty() { ".".into() } else { above });
    }
    if let Some(file) = file {
        words.extend(["-p".into(), file.into()]);
    }
    if let Some(name) = name {
        // The whole name of a test ends so; a class holds several.
        let end = if name
            .split("::")
            .last()
            .is_some_and(|n| n.starts_with("test"))
        {
            ""
        } else {
            ".*"
        };
        words.extend(["-k".into(), format!("*.{}{end}", name.replace("::", "."))]);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An environment, whose Python is there or not.
    fn environment(at: &Path, works: bool) {
        std::fs::create_dir_all(python_in(at).parent().unwrap()).unwrap();
        std::fs::write(at.join("pyvenv.cfg"), "version = 3.14\n").unwrap();
        if works {
            std::fs::write(python_in(at), "").unwrap();
        }
    }

    #[test]
    fn the_tests_of_a_file_run_from_the_folder_of_its_project() {
        let top = std::env::temp_dir().join(format!("vyron-python-in-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        for (file, text) in [
            ("tests/test_all.py", ""),
            ("packages/a/pyproject.toml", "[project]\n"),
            ("packages/a/.venv/test_no.py", ""),
            ("packages/b/pyproject.toml", "[project]\n"),
            ("packages/b/tests/unit/test_b.py", ""),
            ("packages/c/pyproject.toml", "[tool.pytest.ini_options]\n"),
            ("alone/tests/unit/conftest.py", ""),
        ] {
            let file = top.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let from = |file: &str| tests_run_in(&top.join(file), &top);
        assert_eq!(from("tests/test_all.py"), top);
        // One that has settings and no test is tested from above.
        assert_eq!(from("packages/a/cart.py"), top);
        assert_eq!(
            from("packages/b/tests/unit/test_b.py"),
            top.join("packages/b")
        );
        // The settings may say where its tests are, by other names.
        assert_eq!(from("packages/c/cart.py"), top.join("packages/c"));
        // A folder of tests is a part of a project, not one.
        std::fs::remove_dir_all(top.join("tests")).unwrap();
        assert_eq!(from("alone/tests/unit/test_a.py"), top);
        assert_eq!(from("test_a.py"), top);
        assert_eq!(tests_run_in(Path::new("elsewhere/test_a.py"), &top), top);
        std::fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn the_nearest_environment_inside_the_project_is_found() {
        let outside = std::env::temp_dir().join(format!("vyron-python-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outside);
        let top = outside.join("shop");
        let deep = top.join("tools").join("stock");
        std::fs::create_dir_all(&deep).unwrap();
        // One outside of the project is not of the project.
        environment(&outside.join(".venv"), true);
        assert_eq!(environment_for(&deep, &top), None);
        // A folder with the name alone is not an environment.
        std::fs::create_dir_all(top.join("env")).unwrap();
        assert_eq!(environment_for(&deep, &top), None);
        environment(&top.join("venv"), true);
        assert_eq!(environment_for(&deep, &top), Some(top.join("venv")));
        environment(&top.join(".venv"), true);
        assert_eq!(environment_for(&deep, &top), Some(top.join(".venv")));
        // The nearest, even broken: whoever asks says so.
        environment(&deep.join(".venv"), false);
        assert_eq!(environment_for(&deep, &top), Some(deep.join(".venv")));
        assert_eq!(python_for(&deep), Some(python_in(&top.join(".venv"))));
        // A terminal types it by its path from the project.
        let own = python_in(Path::new(".venv")).to_string_lossy().into_owned();
        assert_eq!(command_for(&deep, &top), own);
        assert_eq!(command_for(&top, &top), own);
        // Without one that works, it is that of the computer.
        std::fs::remove_file(python_in(&top.join(".venv"))).unwrap();
        std::fs::remove_file(python_in(&top.join("venv"))).unwrap();
        assert!(["python3", "python"].contains(&command_for(&top, &top).as_str()));
        // A file outside of the project: its own folder only.
        let alone = outside.join("alone");
        std::fs::create_dir_all(&alone).unwrap();
        assert_eq!(environment_for(&alone, &top), None);
        std::fs::remove_dir_all(&outside).unwrap();
    }

    #[test]
    fn unittest_runs_the_tests_of_a_project_that_does_not_say_pytest() {
        let top = std::env::temp_dir().join(format!("vyron-unittest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("tests")).unwrap();
        let write = |file: &str, text: &str| std::fs::write(top.join(file), text).unwrap();
        let cases =
            "import unittest\n\nclass Basket(unittest.TestCase):\n    def test_a(self): pass\n";
        // Nothing known: pytest, as before.
        assert_eq!(tests_of(&top), (Tests::Pytest, ""));
        write("tests/test_cart.py", cases);
        write("pyproject.toml", "[project]\nname = \"shop\"\n");
        assert_eq!(tests_of(&top), (Tests::Unittest, "tests"));
        assert_eq!(runner(&top, cases), Tests::Unittest);
        assert!(has_tests(cases) && !has_tests("test_count = 3\n"));
        // A test that is not in a class of cases is only read by pytest.
        assert_eq!(runner(&top, "def test_a():\n    pass\n"), Tests::Pytest);
        let mixed = format!("import pytest\n{cases}");
        assert_eq!(runner(&top, &mixed), Tests::Pytest);
        write("tests/test_other.py", "def test_b():\n    pass\n");
        assert_eq!(tests_of(&top), (Tests::Pytest, ""));
        std::fs::remove_file(top.join("tests/test_other.py")).unwrap();
        // The project says pytest: it runs those of `unittest` too.
        write("requirements-dev.txt", "pytest>=8\n");
        assert_eq!(tests_of(&top), (Tests::Pytest, ""));
        assert_eq!(runner(&top, cases), Tests::Pytest);
        std::fs::remove_file(top.join("requirements-dev.txt")).unwrap();
        let packages = if cfg!(windows) {
            ".venv/Lib/site-packages/pytest"
        } else {
            ".venv/lib/python3.14/site-packages/pytest"
        };
        std::fs::create_dir_all(top.join(packages)).unwrap();
        write(".venv/pyvenv.cfg", "");
        assert_eq!(runner(&top, cases), Tests::Pytest);
        std::fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn unittest_is_told_where_to_look() {
        let top = std::env::temp_dir().join(format!("vyron-discover-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("shop/tests")).unwrap();
        let words = |dir, file, name| unittest_words(&top, dir, file, name).join(" ");
        assert_eq!(words("", None, None), "-m unittest discover -v -s .");
        assert_eq!(
            words("shop/tests", Some("test_a.py"), Some("Basket::test_a")),
            "-m unittest discover -v -s shop/tests -p test_a.py -k *.Basket.test_a"
        );
        assert_eq!(
            words("shop/tests", Some("test_a.py"), Some("Basket")),
            "-m unittest discover -v -s shop/tests -p test_a.py -k *.Basket.*"
        );
        std::fs::write(top.join("shop/tests/__init__.py"), "").unwrap();
        assert_eq!(
            words("shop/tests", None, None),
            "-m unittest discover -v -s shop/tests -t shop"
        );
        std::fs::write(top.join("shop/__init__.py"), "").unwrap();
        assert_eq!(
            words("shop/tests", None, None),
            "-m unittest discover -v -s shop/tests -t ."
        );
        std::fs::remove_dir_all(&top).unwrap();
    }
}
