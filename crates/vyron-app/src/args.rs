//! The command line: `vyron [PATH]...`.

use std::ffi::OsString;
use std::path::PathBuf;

/// What the command line asks.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Opens the window, with these folders and files.
    Run(Vec<PathBuf>),
    /// Prints the help.
    Help,
    /// Prints the version and its commit.
    Version,
}

/// The help of the command line.
pub const HELP: &str = "\
VYRON — The IDE that understands your code.

Usage: vyron [PATH]...

  PATH            a folder to open as the project, or files to open
  -h, --help      print this help
  -V, --version   print the version, its commit and the date

Settings: the config.toml file in VYRON's settings folder
(Preferences → Open the file). Log: VYRON_LOG=debug for details.
";

/// Reads the arguments (without the program's name).
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Action, String> {
    let mut paths = Vec::new();
    let mut only_paths = false;
    for arg in args {
        if !only_paths
            && let Some(flag) = arg.to_str().filter(|a| a.starts_with('-') && a.len() > 1)
        {
            match flag {
                "-h" | "--help" => return Ok(Action::Help),
                "-V" | "--version" => return Ok(Action::Version),
                "--" => only_paths = true,
                other => return Err(format!("unknown option: {other}\n\n{HELP}")),
            }
            continue;
        }
        paths.push(PathBuf::from(arg));
    }
    Ok(Action::Run(paths))
}

/// Splits paths into a project folder (the first folder) and files.
pub fn split(paths: Vec<PathBuf>) -> (Option<PathBuf>, Vec<PathBuf>) {
    let mut folder = None;
    let mut files = Vec::new();
    for path in paths {
        if folder.is_none() && path.is_dir() {
            folder = Some(path);
        } else {
            files.push(path);
        }
    }
    (folder, files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Result<Action, String> {
        parse(a.iter().map(OsString::from))
    }

    #[test]
    fn reads_the_command_line() {
        assert_eq!(args(&[]), Ok(Action::Run(vec![])));
        assert_eq!(args(&["--version"]), Ok(Action::Version));
        assert_eq!(args(&["src", "-h"]), Ok(Action::Help));
        assert_eq!(
            args(&["a.rs", "--", "-weird"]),
            Ok(Action::Run(vec!["a.rs".into(), "-weird".into()]))
        );
        assert_eq!(args(&["-"]), Ok(Action::Run(vec!["-".into()])));
        assert!(args(&["--nope"]).unwrap_err().contains("--nope"));
    }

    #[test]
    fn the_first_folder_is_the_project() {
        let here = std::env::temp_dir();
        let (folder, files) = split(vec!["a.rs".into(), here.clone(), here.clone()]);
        assert_eq!(folder, Some(here.clone()));
        assert_eq!(files, vec![PathBuf::from("a.rs"), here]);
    }
}
