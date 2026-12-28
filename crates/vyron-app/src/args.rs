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
    /// Makes the key of an author of extensions, in this file.
    NewKey(PathBuf),
    /// Signs the extension of a folder, with the key of a file.
    Sign {
        /// The folder of the extension.
        folder: PathBuf,
        /// The file of the key.
        key: PathBuf,
    },
}

/// The help of the command line.
pub const HELP: &str = "\
VYRON — The IDE that understands your code.

Usage: vyron [PATH]...
       vyron --new-extension-key FILE
       vyron --sign-extension FOLDER FILE

  PATH            a folder to open as the project, or files to open
  -h, --help      print this help
  -V, --version   print the version, its commit and the date

  --new-extension-key FILE      make your key as an author of extensions: keep
                                this file, and never give it to anyone
  --sign-extension FOLDER FILE  sign the extension of a folder with your key

Settings: the config.toml file in VYRON's settings folder
(Preferences → Open the file). Log: VYRON_LOG=debug for details.
";

/// Reads the arguments (without the program's name).
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Action, String> {
    let mut paths = Vec::new();
    let mut only_paths = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if !only_paths
            && let Some(flag) = arg.to_str().filter(|a| a.starts_with('-') && a.len() > 1)
        {
            match flag {
                "-h" | "--help" => return Ok(Action::Help),
                "-V" | "--version" => return Ok(Action::Version),
                "--" => only_paths = true,
                "--new-extension-key" => {
                    let [file] = exactly(flag, args)?;
                    return Ok(Action::NewKey(file));
                }
                "--sign-extension" => {
                    let [folder, key] = exactly(flag, args)?;
                    return Ok(Action::Sign { folder, key });
                }
                other => return Err(format!("unknown option: {other}\n\n{HELP}")),
            }
            continue;
        }
        paths.push(PathBuf::from(arg));
    }
    Ok(Action::Run(paths))
}

/// What an option is given: no more, no less.
fn exactly<const N: usize>(
    flag: &str,
    rest: impl Iterator<Item = OsString>,
) -> Result<[PathBuf; N], String> {
    let rest: Vec<PathBuf> = rest.map(PathBuf::from).collect();
    let wrong = |rest: Vec<PathBuf>| {
        let given = rest.len();
        format!("{flag} takes {N} path(s), {given} given\n\n{HELP}")
    };
    rest.try_into().map_err(wrong)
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
    fn an_author_makes_a_key_and_signs() {
        let key = Action::NewKey("nora.key".into());
        assert_eq!(args(&["--new-extension-key", "nora.key"]), Ok(key));
        let sign = Action::Sign {
            folder: "sort".into(),
            key: "nora.key".into(),
        };
        assert_eq!(args(&["--sign-extension", "sort", "nora.key"]), Ok(sign));
        for (wrong, given) in [
            (&["--sign-extension", "sort"][..], "2 path(s), 1 given"),
            (&["--new-extension-key"][..], "1 path(s), 0 given"),
            (&["--new-extension-key", "a", "b"][..], "1 path(s), 2 given"),
        ] {
            assert!(args(wrong).unwrap_err().contains(given), "{wrong:?}");
        }
    }

    #[test]
    fn the_first_folder_is_the_project() {
        let here = std::env::temp_dir();
        let (folder, files) = split(vec!["a.rs".into(), here.clone(), here.clone()]);
        assert_eq!(folder, Some(here.clone()));
        assert_eq!(files, vec![PathBuf::from("a.rs"), here]);
    }
}
