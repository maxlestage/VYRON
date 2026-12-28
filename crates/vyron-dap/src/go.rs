//! Go: what F5 debugs from a file of Go, how it is built, and what Delve,
//! its debugger, needs.
//!
//! Delve can build the program itself, but then says nothing before the
//! build is over, puts what it built in the project, and leaves it there
//! when it is stopped short. VYRON builds it, as it does for Rust and C, in
//! a folder of its own, and Delve only runs it.

use crate::adapters::{Adapter, Kind, Plan, Problem, launch_arguments, root_with, run_build};
use crate::folder::Folder;
use crate::there::{There, built_at};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use vyron_core::go;
use vyron_core::process::{no_window, plain, which, which_of_go};

/// The command that installs Delve, in the folder of the programs of Go.
const INSTALL: &str = "go install github.com/go-delve/delve/cmd/dlv@latest";

/// The first Go that brings by itself the newer one that a program needs:
/// with an older one, `go install` of today's Delve fails.
const FIRST: (u32, u32) = (1, 21);

/// What a file of Go is debugged as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    /// The program of its folder.
    Package,
    /// The tests of its folder.
    Tests,
    /// A program on its own, that its folder does not know.
    Alone,
    /// The tests of the file alone, which belongs to no module.
    TestsAlone,
    /// A part of other programs.
    Library,
}

impl What {
    fn is_tests(self) -> bool {
        matches!(self, What::Tests | What::TestsAlone)
    }
}

/// Whether a file is one of tests.
fn is_test(file: &Path) -> bool {
    file.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with("_test.go"))
}

/// What a file is debugged as.
fn what(file: &Path) -> What {
    let text = go::head(file);
    let name = go::package(&text).map(|(name, _)| name);
    match (is_test(file), go::has_package(file, &text)) {
        (true, true) => What::Tests,
        (true, false) => What::TestsAlone,
        _ if name != Some("main") => What::Library,
        (false, true) => What::Package,
        (false, false) => What::Alone,
    }
}

/// The name of the program Go makes of a folder.
fn name_of(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || "program".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The program a file belongs to (see [`crate::adapters::program_of`]): its
/// folder, whose files make one program, and another one with its tests. That
/// of a library is its folder too: one just made, still empty, is not yet the
/// program that it will be.
pub(crate) fn program_of(file: &Path) -> PathBuf {
    let Some(folder) = file.parent() else {
        return file.to_path_buf();
    };
    match what(file) {
        What::Package | What::Library => folder.to_path_buf(),
        What::Tests => folder.join(format!("{}.test", name_of(folder))),
        What::Alone | What::TestsAlone => file.to_path_buf(),
    }
}

/// The files of Go of a folder, in the order of their names.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "go"))
        .collect();
    all.sort();
    all
}

/// What to open to debug a file of a library: the program of its module, at
/// its usual places, else the tests of its folder. As the person sees it
/// from the folder open.
fn to_open(file: &Path, top: Option<&Path>) -> Option<String> {
    let folder = file.parent()?;
    let root = root_with(file, "go.mod", None).unwrap_or_else(|| folder.to_path_buf());
    let mut places = vec![root.clone()];
    let commands = std::fs::read_dir(root.join("cmd")).into_iter().flatten();
    let mut commands: Vec<PathBuf> = commands.flatten().map(|entry| entry.path()).collect();
    commands.sort();
    places.extend(commands);
    let program = places.iter().find_map(|place| {
        let mut files = files(place);
        files.retain(|file| what(file) == What::Package);
        // Where a program starts, when its file has the usual name.
        let main = files.iter().position(|file| file.ends_with("main.go"));
        files.into_iter().nth(main.unwrap_or(0))
    });
    let found = program.or_else(|| files(folder).into_iter().find(|file| is_test(file)))?;
    let shown = top.and_then(|top| found.strip_prefix(top).ok());
    let shown = shown
        .or_else(|| found.strip_prefix(&root).ok())
        .unwrap_or(&found);
    Some(shown.display().to_string())
}

/// The two first numbers of a version of Go: `go1.24.7` and `1.24rc1` are
/// 1.24.
fn version(text: &str) -> Option<(u32, u32)> {
    let mut numbers = text.trim().trim_start_matches("go").split('.');
    let major = numbers.next()?.parse().ok()?;
    let minor = numbers.next().unwrap_or("0");
    let end = minor.find(|c: char| !c.is_ascii_digit());
    let minor = minor[..end.unwrap_or(minor.len())].parse().ok()?;
    Some((major, minor))
}

/// Asks Go its version, that of the one installed: not that of the newer one
/// it would bring for the folder it runs in.
fn ask_version(go: &Path) -> Option<String> {
    let said = no_window(&mut Command::new(go))
        .arg("version")
        .env("GOTOOLCHAIN", "local")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    version_in(&String::from_utf8_lossy(&said.stdout))
}

/// The version in what it says: `go version go1.27.5 linux/amd64`.
pub(crate) fn version_in(said: &str) -> Option<String> {
    let version = said.split_whitespace().nth(2)?;
    Some(version.trim_start_matches("go").to_owned())
}

/// Delve, or what is missing.
pub(crate) fn delve() -> Result<Adapter, Problem> {
    tools().map(|(_, adapter)| adapter)
}

/// Go and Delve, or what is missing.
fn tools() -> Result<(PathBuf, Adapter), Problem> {
    let go = which("go").ok_or_else(|| Problem::Missing {
        adapter: "Go",
        install: "https://go.dev/dl/".to_owned(),
    })?;
    let Some(program) = which_of_go("dlv") else {
        return Err(missing(ask_version(&go), false));
    };
    let adapter = Adapter {
        kind: Kind::Delve,
        program,
        args: vec!["dap".into()],
    };
    Ok((go, adapter))
}

/// Delve is missing, `there` in the container of the project; or this version
/// of Go cannot bring it.
pub(crate) fn missing(go: Option<String>, there: bool) -> Problem {
    let adapter = Kind::Delve.name();
    let install = INSTALL.to_owned();
    match go.filter(|has| version(has).is_some_and(|v| v < FIRST)) {
        Some(has) => Problem::OldGo {
            has,
            needs: format!("{}.{}", FIRST.0, FIRST.1),
        },
        None if there => Problem::MissingThere { adapter, install },
        None => Problem::Missing { adapter, install },
    }
}

/// What Delve needs, from the words with which it refuses to start a
/// program, or leaves before it called; none when they are about something
/// else.
pub(crate) fn refusal(words: &str) -> Option<Problem> {
    let between = |start: &str, end: &str| {
        let text = words.split_once(start)?.1;
        let word = text.split_once(end)?.0.trim_start_matches("go");
        version(word).map(|_| word.to_owned())
    };
    if words.contains("is too old for this version of Delve") {
        return Some(Problem::OldGo {
            has: between("Go version ", " ")?,
            needs: between("minimum supported version ", ",")?,
        });
    }
    if words.contains("Version of Delve is too old") {
        return Some(Problem::OldDelve {
            go: Some(between("Go version ", " ")?),
            install: INSTALL.to_owned(),
        });
    }
    // Before its version 1.24, Delve takes the file where it is to call for
    // the name of a computer; the first ones cannot call, nor speak at all.
    let called = words.contains("Failed to connect to the DAP client: dial tcp")
        && words.contains("unknown port");
    let first = ["unknown flag: --client-addr", "unknown command \"dap\""];
    if called || first.iter().any(|said| words.contains(said)) {
        return Some(Problem::OldDelve {
            go: None,
            install: INSTALL.to_owned(),
        });
    }
    // On macOS, Delve works with the debugger of Apple, which asks for the
    // password at each session until the second command is run.
    words
        .contains("debugserver or lldb-server not found")
        .then(|| Problem::Missing {
            adapter: "debugserver",
            install: "xcode-select --install && sudo /usr/sbin/DevToolsSecurity -enable".to_owned(),
        })
}

/// What Go is asked to build what is debugged, into `program`.
fn words(what: What, file: &str, program: &str) -> Vec<String> {
    let mut words = match what.is_tests() {
        true => vec!["test", "-c"],
        // The state of the repository is not asked for: Git may refuse to
        // tell it, and the build then fails.
        false => vec!["build", "-buildvcs=false"],
    };
    // Neither shortened nor merged by the compiler, so that each line and
    // each variable is there; and with the whole paths of the files.
    words.extend(["-trimpath=false", "-gcflags=all=-N -l", "-o", program]);
    words.push(match what {
        What::Alone | What::TestsAlone => file,
        _ => ".",
    });
    words.into_iter().map(str::to_owned).collect()
}

/// The command that builds with these words, in `folder`.
fn build(go: &Path, words: &[String], folder: &Path) -> Command {
    let mut command = Command::new(go);
    command.args(words);
    // Go names the files from `PWD`, when it is the folder it runs in: they
    // are then those of the editor, even when a link leads there.
    let folder = plain(folder);
    command.env("PWD", &folder).current_dir(&folder);
    command
}

/// The command of a build, as it is typed in a terminal.
fn told(words: &[String]) -> String {
    let args = words.iter().map(|arg| {
        if arg.contains(' ') {
            format!(" \"{arg}\"")
        } else {
            format!(" {arg}")
        }
    });
    std::iter::once("go".to_owned()).chain(args).collect()
}

/// Gets ready to debug a file of Go (see [`crate::adapters::prepare`]).
pub(crate) fn prepare(
    file: &Path,
    top: Option<&Path>,
    args: &[String],
    there: Option<&There>,
    say: &mut dyn FnMut(String),
    cancel: &AtomicBool,
) -> Result<Plan, Problem> {
    let what = what(file);
    if what == What::Library {
        return Err(Problem::GoLibrary {
            open: to_open(file, top),
        });
    }
    let folder = file.parent().unwrap_or(file);
    let own = match what {
        What::Alone | What::TestsAlone => file.with_extension(""),
        _ => folder.to_path_buf(),
    };
    let end = if what.is_tests() { ".test" } else { "" };
    let name = format!("{}{end}", name_of(&own));
    let (adapter, program, built) = match there {
        Some(there) => {
            let (go, adapter) = there.go(folder)?;
            let program = built_at(&own, &name);
            let words = words(what, &there.sides.there(file).unwrap_or_default(), &program);
            say(told(&words));
            there.go_build(&go, &words, &program, folder, say)?;
            (adapter, PathBuf::from(program), None)
        }
        None => {
            let (go, adapter) = tools()?;
            let built = Folder::new().map_err(|e| Problem::Other(e.to_string()))?;
            let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
            let program = built.path().join(name);
            let file = plain(file);
            let words = words(what, &file.to_string_lossy(), &program.to_string_lossy());
            say(told(&words));
            run_build(build(&go, &words, folder), say, cancel)?;
            if !program.is_file() {
                return Err(Problem::NoProgram);
            }
            (adapter, program, Some(Arc::new(built)))
        }
    };
    // Tests run in their folder, as `go test` has them do, and say which
    // passed; a program runs in the folder open.
    let (cwd, args) = if what.is_tests() {
        let verbose = std::iter::once("-test.v".to_owned());
        (folder, verbose.chain(args.iter().cloned()).collect())
    } else {
        (top.unwrap_or(folder), args.to_vec())
    };
    Ok(Plan {
        launch: launch_arguments(adapter.kind, &program, &args, cwd),
        adapter,
        cwd: cwd.to_path_buf(),
        built,
        attached: false,
        there: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module with a program in `cmd/shop`, a library in `price`, and
    /// programs on their own.
    fn module() -> Folder {
        let dir = Folder::new().unwrap();
        for (file, text) in [
            ("go.mod", "module example.com/shop\n"),
            ("cmd/shop/main.go", "package main\n"),
            ("cmd/shop/till.go", "package main\n"),
            ("cmd/shop/till_test.go", "package main\n"),
            ("price/price.go", "package price\n"),
            ("price/price_test.go", "package price_test\n"),
            ("price/list.go", "//go:build ignore\n\npackage main\n"),
        ] {
            let file = dir.path().join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        dir
    }

    #[test]
    fn what_each_file_is_debugged_as() {
        let dir = module();
        let of = |file: &str| {
            let file = dir.path().join(file);
            (what(&file), program_of(&file))
        };
        let at = |file: &str| dir.path().join(file);
        let shop = (What::Package, at("cmd/shop"));
        assert_eq!(of("cmd/shop/main.go"), shop);
        assert_eq!(of("cmd/shop/till.go"), shop);
        let tests = (What::Tests, at("cmd/shop/shop.test"));
        assert_eq!(of("cmd/shop/till_test.go"), tests);
        let tests = (What::Tests, at("price/price.test"));
        assert_eq!(of("price/price_test.go"), tests);
        let library = (What::Library, at("price"));
        assert_eq!(of("price/price.go"), library);
        assert_eq!(of("price/list.go"), (What::Alone, at("price/list.go")));
        // A file being written is of its folder already.
        std::fs::write(at("cmd/shop/new.go"), "").unwrap();
        let new = (What::Library, at("cmd/shop"));
        assert_eq!(of("cmd/shop/new.go"), new);
        // Without a module, each file is on its own.
        std::fs::remove_file(at("go.mod")).unwrap();
        if root_with(&at("a.go"), "go.mod", None).is_none() {
            assert_eq!(of("cmd/shop/main.go").0, What::Alone);
            assert_eq!(of("price/price_test.go").0, What::TestsAlone);
            assert_eq!(of("price/price.go").0, What::Library);
        }
    }

    #[test]
    fn a_library_says_what_to_open() {
        let dir = module();
        let library = dir.path().join("price/price.go");
        let shown = |parts: &[&str]| Some(parts.iter().collect::<PathBuf>().display().to_string());
        let program = shown(&["cmd", "shop", "main.go"]);
        assert_eq!(to_open(&library, Some(dir.path())), program);
        assert_eq!(to_open(&library, None), program);
        let refused = prepare(
            &library,
            Some(dir.path()),
            &[],
            None,
            &mut |line| panic!("{line}"),
            &AtomicBool::new(false),
        );
        let library_of = |open| Some(Problem::GoLibrary { open });
        assert_eq!(refused.err(), library_of(program));
        std::fs::remove_dir_all(dir.path().join("cmd")).unwrap();
        let tests = shown(&["price", "price_test.go"]);
        assert_eq!(to_open(&library, Some(dir.path())), tests);
        std::fs::remove_file(dir.path().join("price/price_test.go")).unwrap();
        assert_eq!(to_open(&library, Some(dir.path())), None);
    }

    #[test]
    fn the_versions_of_go_are_read() {
        for (text, wanted) in [
            ("go1.24.7", Some((1, 24))),
            ("1.26", Some((1, 26))),
            ("1.27rc2", Some((1, 27))),
            ("go2", Some((2, 0))),
            ("devel", None),
            ("", None),
        ] {
            assert_eq!(version(text), wanted, "{text}");
        }
        assert!(version("1.9") < Some(FIRST));
    }

    #[test]
    fn what_delve_needs_is_told_from_its_refusal() {
        let old = "Failed to launch: Go version go1.24.7 is too old for this version of Delve (minimum supported version 1.26, suppress this error with --check-go-version=false)";
        let too_old = Problem::OldGo {
            has: "1.24.7".into(),
            needs: "1.26".into(),
        };
        assert_eq!(refusal(old), Some(too_old));
        let new = "Failed to launch: Version of Delve is too old for Go version go1.30 (maximum supported version 1.28, suppress this error with --check-go-version=false)";
        let too_new = Problem::OldDelve {
            go: Some("1.30".into()),
            install: INSTALL.into(),
        };
        assert_eq!(refusal(new), Some(too_new));
        // What Delve 1.23.1 and 1.6.1 write as they leave.
        for ancient in [
            "Failed to connect to the DAP client: dial tcp: lookup tcp//tmp/vyron-debug-41-0/d: unknown port",
            "Error: unknown flag: --client-addr\nUsage:\n  dlv dap [flags]",
            "Error: unknown command \"dap\" for \"dlv\"\nRun 'dlv --help' for usage.",
        ] {
            let too_old = Problem::OldDelve {
                go: None,
                install: INSTALL.into(),
            };
            assert_eq!(refusal(ancient), Some(too_old), "{ancient}");
        }
        // One that is not too old, and could not call.
        let gone = "Failed to connect to the DAP client: dial unix /tmp/d: connect: no such file or directory";
        assert_eq!(refusal(gone), None);
        let apple = "Failed to launch: could not launch process: debugserver or lldb-server not found: install Xcode's command line tools or lldb-server";
        assert!(matches!(
            refusal(apple),
            Some(Problem::Missing {
                adapter: "debugserver",
                ..
            })
        ));
        assert_eq!(refusal("Failed to launch: no such file"), None);
    }

    #[test]
    fn a_file_on_its_own_is_built_alone() {
        let (go, folder) = (Path::new("go"), std::env::temp_dir());
        let (file, out) = (folder.join("price_test.go"), folder.join("price.test"));
        let (file, out) = (file.display().to_string(), out.display().to_string());
        let args = |what| -> Vec<String> {
            let command = build(go, &words(what, &file, &out), &folder);
            let args = command.get_args();
            args.map(|a| a.to_string_lossy().into_owned()).collect()
        };
        let whole = args(What::Tests);
        assert_eq!((&whole[0][..], &whole[1][..]), ("test", "-c"));
        assert_eq!(whole.last().map(String::as_str), Some("."));
        let alone = args(What::TestsAlone);
        assert_eq!(alone.last(), Some(&file));
        assert_eq!(args(What::Alone)[0], "build");
        let said = told(&words(What::Package, &file, "shop"));
        assert_eq!(
            said,
            "go build -buildvcs=false -trimpath=false \"-gcflags=all=-N -l\" -o shop ."
        );
    }
}
