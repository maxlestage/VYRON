//! The command line: `vyron [PATH]...`.

use std::ffi::OsString;
use std::path::PathBuf;
use vyron_extensions::author::Kind;

/// What the command line asks.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Opens the window, with these folders and files.
    Run(Vec<PathBuf>),
    /// Prints the help.
    Help,
    /// Prints the version and its commit.
    Version,
    /// Writes a first extension in this folder.
    NewExtension(PathBuf, Kind),
    /// Runs a command of the extension of a folder on the text of a file.
    Try {
        /// The folder of the extension.
        folder: PathBuf,
        /// The command, by its id; none asks which there are.
        command: Option<OsString>,
        /// The file.
        file: Option<PathBuf>,
    },
    /// Builds the extension of a folder, and looks at it.
    Build(PathBuf),
    /// Puts the extension of a folder in a catalog.
    Publish {
        /// The folder of the extension.
        folder: PathBuf,
        /// That of the catalog.
        catalog: PathBuf,
    },
    /// Takes an extension back from a catalog.
    Withdraw {
        /// Its id.
        id: String,
        /// The folder of the catalog.
        catalog: PathBuf,
        /// Why, for whoever has it.
        why: String,
    },
    /// Looks at an extension as it is before it goes in the catalog of VYRON.
    Check {
        /// The folder of the extension.
        folder: PathBuf,
        /// The folder of the catalog it would go in.
        catalog: Option<PathBuf>,
    },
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
       vyron --new-extension FOLDER
       vyron --try-extension FOLDER [COMMAND [FILE]]
       vyron --build-extension FOLDER
       vyron --new-extension-key FILE
       vyron --sign-extension FOLDER FILE
       vyron --publish-extension FOLDER CATALOG
       vyron --withdraw-extension ID CATALOG WHY
       vyron --check-extension FOLDER [CATALOG]

  PATH            a folder to open as the project, or files to open
  -h, --help      print this help
  -V, --version   print the version, its commit and the date

  --new-extension FOLDER        write a first extension in a new folder, in
                                Rythme; --new-rust-extension, in Rust;
                                --new-go-extension, in Go
  --try-extension FOLDER COMMAND FILE
                                run a command of it on the text of a file, all
                                selected: its answer is printed, the file is
                                not changed; without a command, say which it has
  --build-extension FOLDER      build it, and check it as when it is installed
  --new-extension-key FILE      make your key as an author of extensions: keep
                                this file, and never give it to anyone
  --sign-extension FOLDER FILE  sign the extension of a folder with your key
  --publish-extension FOLDER CATALOG
                                put it in a catalog, a folder that any website
                                can serve as it is; made if it is not there
  --withdraw-extension ID CATALOG WHY
                                take one back from it: whoever has it is told
                                why, in quotes
  --check-extension FOLDER CATALOG
                                say what the catalog of VYRON would refuse of
                                it, before you propose it; CATALOG is the one
                                it would go in, and may be left out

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
                "--new-extension" | "--new-rust-extension" | "--new-go-extension" => {
                    let [folder] = exactly(flag, args)?;
                    let kind = match flag {
                        "--new-extension" => Kind::Rythme,
                        "--new-go-extension" => Kind::Go,
                        _ => Kind::Rust,
                    };
                    return Ok(Action::NewExtension(folder, kind));
                }
                "--build-extension" => {
                    let [folder] = exactly(flag, args)?;
                    return Ok(Action::Build(folder));
                }
                "--try-extension" => {
                    let mut rest: Vec<OsString> = args.collect();
                    if !(1..=3).contains(&rest.len()) {
                        let given = rest.len();
                        return Err(format!(
                            "{flag} takes a folder, a command and a file, {given} given\n\n{HELP}"
                        ));
                    }
                    rest.resize(3, OsString::new());
                    let mut rest = rest.into_iter().map(|a| Some(a).filter(|a| !a.is_empty()));
                    let mut next = || rest.next().flatten();
                    return Ok(Action::Try {
                        folder: next().unwrap_or_default().into(),
                        command: next(),
                        file: next().map(PathBuf::from),
                    });
                }
                "--publish-extension" => {
                    let [folder, catalog] = exactly(flag, args)?;
                    return Ok(Action::Publish { folder, catalog });
                }
                "--check-extension" => {
                    let mut rest: Vec<PathBuf> = args.map(PathBuf::from).collect();
                    if !(1..=2).contains(&rest.len()) {
                        let given = rest.len();
                        return Err(format!(
                            "{flag} takes a folder, and a catalog, {given} given\n\n{HELP}"
                        ));
                    }
                    let catalog = (rest.len() == 2).then(|| rest.remove(1));
                    return Ok(Action::Check {
                        folder: rest.remove(0),
                        catalog,
                    });
                }
                "--withdraw-extension" => {
                    let [id, catalog, why] = exactly(flag, args)?;
                    let text = |given: PathBuf| given.to_string_lossy().into_owned();
                    return Ok(Action::Withdraw {
                        id: text(id),
                        catalog,
                        why: text(why),
                    });
                }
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
        format!("{flag} takes {N} thing(s), {given} given\n\n{HELP}")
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
        let publish = Action::Publish {
            folder: "sort".into(),
            catalog: "ours".into(),
        };
        assert_eq!(args(&["--publish-extension", "sort", "ours"]), Ok(publish));
        let withdraw = Action::Withdraw {
            id: "nora.sort".into(),
            catalog: "ours".into(),
            why: "It is wrong.".into(),
        };
        let given = ["--withdraw-extension", "nora.sort", "ours", "It is wrong."];
        assert_eq!(args(&given), Ok(withdraw));
        let check = |catalog: Option<&str>| {
            Ok(Action::Check {
                folder: "sort".into(),
                catalog: catalog.map(PathBuf::from),
            })
        };
        assert_eq!(args(&["--check-extension", "sort"]), check(None));
        let given = ["--check-extension", "sort", "ours"];
        assert_eq!(args(&given), check(Some("ours")));
        for (wrong, given) in [
            (&["--check-extension"][..], "0 given"),
            (&["--publish-extension", "sort"][..], "2 thing(s), 1 given"),
            (&["--sign-extension", "sort"][..], "2 thing(s), 1 given"),
            (&["--new-extension-key"][..], "1 thing(s), 0 given"),
            (
                &["--new-extension-key", "a", "b"][..],
                "1 thing(s), 2 given",
            ),
        ] {
            assert!(args(wrong).unwrap_err().contains(given), "{wrong:?}");
        }
    }

    #[test]
    fn an_author_starts_tries_and_builds() {
        let new = |kind| Ok(Action::NewExtension("sort".into(), kind));
        assert_eq!(args(&["--new-extension", "sort"]), new(Kind::Rythme));
        assert_eq!(args(&["--new-rust-extension", "sort"]), new(Kind::Rust));
        assert_eq!(args(&["--new-go-extension", "sort"]), new(Kind::Go));
        let built = Ok(Action::Build("sort".into()));
        assert_eq!(args(&["--build-extension", "sort"]), built);
        let tried = |command: Option<&str>, file: Option<&str>| {
            Ok(Action::Try {
                folder: "sort".into(),
                command: command.map(OsString::from),
                file: file.map(PathBuf::from),
            })
        };
        assert_eq!(args(&["--try-extension", "sort"]), tried(None, None));
        let one = args(&["--try-extension", "sort", "up"]);
        assert_eq!(one, tried(Some("up"), None));
        let all = args(&["--try-extension", "sort", "up", "a.txt"]);
        assert_eq!(all, tried(Some("up"), Some("a.txt")));
        for wrong in [
            &["--try-extension"][..],
            &["--try-extension", "a", "b", "c", "d"],
            &["--build-extension"],
            &["--new-extension", "a", "b"],
        ] {
            assert!(args(wrong).unwrap_err().contains(" given"), "{wrong:?}");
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
