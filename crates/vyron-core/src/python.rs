//! The Python of a project: that of its virtual environment, else that of
//! the computer. The notebooks, the debugger, the tasks and the tests look
//! for it here.
//!
//! An environment is code of the project: what is found here only runs once
//! the folder is trusted.

use crate::process::{find, which};
use std::path::{Path, PathBuf};

/// The names a virtual environment has in a project, the most usual first.
const ENVIRONMENTS: [&str; 3] = [".venv", "venv", "env"];

/// Where the Python of an environment is, there or not.
pub fn python_in(environment: &Path) -> PathBuf {
    if cfg!(windows) {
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
        .map(|environment| python_in(&environment))
        .find(|python| python.is_file())
}

/// What a terminal opened in `top` types to start the Python of `dir`: that
/// of the environment of the project, by its path from `top`, or the name of
/// the one of the computer. pytest and what the project uses are installed in
/// the first one, and often nowhere else.
pub fn command_for(dir: &Path, top: &Path) -> String {
    let own = of_project(dir, top);
    if let Some(own) = own.as_deref().and_then(|own| own.strip_prefix(top).ok()) {
        return own.to_string_lossy().into_owned();
    }
    if cfg!(windows) || find(COMMAND).is_some() {
        COMMAND.to_owned()
    } else {
        "python".to_owned()
    }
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
}
