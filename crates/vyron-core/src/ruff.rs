//! ruff, which formats Python: the usual servers of Python do not. Used
//! when it is installed, with what the project asks of it.
//!
//! That of an environment is code of the project: like its Python, it only
//! runs once the folder is trusted.

use crate::process::{no_window, which};
use crate::python;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The ruff of an environment, there or not: beside its Python.
fn ruff_in(environment: &Path) -> PathBuf {
    python::python_in(environment).with_file_name(if cfg!(windows) { "ruff.exe" } else { "ruff" })
}

/// The ruff of the environment of the project that `dir` is in.
fn of_project(dir: &Path, top: &Path) -> Option<PathBuf> {
    let environment = python::environment_for(dir, top)?;
    Some(ruff_in(&environment)).filter(|ruff| ruff.is_file())
}

/// The ruff to format the files of `dir`: that of the environment of the
/// project, else that of the computer.
pub fn ruff_for(dir: &Path, top: &Path) -> Option<PathBuf> {
    of_project(dir, top).or_else(|| which("ruff"))
}

/// What a terminal opened in `root` types to start ruff.
pub fn command_for(root: &Path) -> String {
    of_project(root, root)
        .as_deref()
        .and_then(|own| own.strip_prefix(root).ok())
        .map_or_else(
            || "ruff".to_owned(),
            |own| own.to_string_lossy().into_owned(),
        )
}

/// Whether the project in `root` says how ruff reads it.
pub fn is_asked_for(root: &Path) -> bool {
    ["ruff.toml", ".ruff.toml"]
        .iter()
        .any(|name| root.join(name).is_file())
        || says(root, &["[tool.ruff"])
}

/// Whether a folder from `dir` up to `top` gives its Python to another
/// formatter: ruff would undo what that one does.
pub fn formats_otherwise(dir: &Path, top: &Path) -> bool {
    dir.ancestors()
        .take_while(|here| here.starts_with(top))
        .find(|here| here.join("pyproject.toml").is_file() || is_asked_for(here))
        .is_some_and(|here| {
            !is_asked_for(here) && says(here, &["[tool.black", "[tool.yapf", "[tool.autopep8"])
        })
}

/// Whether a line of `pyproject.toml` starts as one of `tables` does.
fn says(root: &Path, tables: &[&str]) -> bool {
    std::fs::read_to_string(root.join("pyproject.toml")).is_ok_and(|text| {
        text.lines()
            .any(|line| tables.iter().any(|table| line.starts_with(table)))
    })
}

/// The text of `file` as `ruff` formats it, or why it could not. Waits for
/// ruff: not on the thread of the window.
pub fn format(ruff: &Path, file: &Path, text: &str) -> Result<String, String> {
    let mut command = Command::new(ruff);
    command
        .args(["format", "--force-exclude", "--stdin-filename"])
        .arg(file)
        .arg("-");
    through(&mut command, file, text)
}

/// What `command` writes when it is given the `text` of `file`, or why it
/// could not. Waits for it: not on the thread of the window.
pub(crate) fn through(command: &mut Command, file: &Path, text: &str) -> Result<String, String> {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = file.parent().filter(|dir| dir.is_dir()) {
        command.current_dir(dir);
    }
    let mut child = no_window(command).spawn().map_err(|e| e.to_string())?;
    let (input, errors) = (child.stdin.take(), child.stderr.take());
    // Each on its own: a full pipe would hold the two others.
    let (out, told) = std::thread::scope(|scope| {
        scope.spawn(move || {
            if let Some(mut input) = input {
                let _ = input.write_all(text.as_bytes());
            }
        });
        let told = scope.spawn(move || {
            let mut told = String::new();
            if let Some(mut errors) = errors {
                let _ = errors.read_to_string(&mut told);
            }
            told
        });
        let mut out = String::new();
        let read = match &mut child.stdout {
            Some(from) => from.read_to_string(&mut out).map(|_| out),
            None => Ok(out),
        };
        (read, told.join().unwrap_or_default())
    });
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() {
        out.map_err(|e| e.to_string())
    } else {
        Err(told.lines().next().unwrap_or_default().trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyron-ruff-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in files {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        dir
    }

    #[test]
    fn the_ruff_of_the_environment_comes_first() {
        let own = ruff_in(Path::new(".venv"));
        let own = own.to_string_lossy();
        let files = [(&*own, ""), (".venv/pyvenv.cfg", ""), ("src/a.py", "")];
        let dir = project("own", &files);
        assert_eq!(command_for(&dir), own);
        assert_eq!(ruff_for(&dir.join("src"), &dir), Some(dir.join(&*own)));
        assert_eq!(command_for(&dir.join("src")), "ruff");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_project_formatted_by_another_tool_is_left_to_it() {
        let files = [
            ("pyproject.toml", "[tool.black]\nline-length = 100\n"),
            ("src/shop/a.py", ""),
            ("api/ruff.toml", ""),
            ("api/b.py", ""),
            ("web/pyproject.toml", "[project]\nname = \"web\"\n"),
        ];
        let dir = project("other", &files);
        assert!(formats_otherwise(&dir.join("src/shop"), &dir));
        assert!(!formats_otherwise(&dir.join("api"), &dir));
        assert!(!formats_otherwise(&dir.join("web"), &dir));
        assert!(!is_asked_for(&dir));
        assert!(is_asked_for(&dir.join("api")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[ignore = "needs ruff"]
    fn formats_with_the_real_ruff() {
        let ruff = which("ruff").expect("ruff");
        let dir = project("real", &[("a.py", "")]);
        let file = dir.join("a.py");
        assert_eq!(
            format(&ruff, &file, "x = {  'a':1 }\n").as_deref(),
            Ok("x = {\"a\": 1}\n")
        );
        // Longer than a pipe holds.
        let long = "x = {  'a':1 }\n".repeat(20_000);
        assert_eq!(format(&ruff, &file, &long).unwrap().lines().count(), 20_000);
        let wrong = format(&ruff, &file, "x = (\n").unwrap_err();
        assert!(wrong.contains("a.py"), "{wrong}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
