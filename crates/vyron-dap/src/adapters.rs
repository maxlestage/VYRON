//! Which debugger goes with which language, how to start it, and how to
//! get the program it debugs: built with Cargo for Rust, compiled with the
//! C compiler for a C or C++ file, built with Go for Go (see `go.rs`), as it
//! is for Python and Rythme.

use crate::folder::Folder;
use crate::there::There;
use crate::{Value, json};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;
use vyron_core::Language;
use vyron_core::process::{self, Sides, kill_tree, no_window, plain, unmarked, which};
use vyron_core::python;
use vyron_core::rust::{self, Target};

/// The debuggers VYRON knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `lldb-dap` (once `lldb-vscode`), of LLVM: Rust, C, C++, Swift.
    Lldb,
    /// GDB, which speaks the protocol itself since its version 14.
    Gdb,
    /// debugpy, for Python.
    Debugpy,
    /// `rythme dap`, which comes with Rythme.
    Rythme,
    /// Delve, for Go: `dlv dap`.
    Delve,
    /// Node itself, for JavaScript and TypeScript: see `node`.
    Node,
}

impl Kind {
    /// Its name, for the person.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Lldb => "lldb-dap",
            Kind::Gdb => "GDB",
            Kind::Debugpy => "debugpy",
            Kind::Rythme => "Rythme",
            Kind::Delve => "Delve",
            Kind::Node => "Node.js",
        }
    }

    /// Whether it speaks on a connection, on which it calls VYRON (see
    /// `call.rs`), rather than on its standard streams.
    pub fn calls(self) -> bool {
        self == Kind::Delve
    }

    /// The thread to look at when a stop names none: Delve does not when
    /// none of the program runs, each part waiting for another. The first
    /// one, where the program starts, is always there.
    pub fn first_thread(self) -> Option<i64> {
        (self == Kind::Delve).then_some(1)
    }

    /// Whether `launch` waits for the breakpoints: GDB may start the program
    /// as soon as it is asked, so it is asked once they are set. The others
    /// are asked at once, and set the breakpoints when they say they are
    /// ready (`initialized`).
    pub fn launches_last(self) -> bool {
        self == Kind::Gdb
    }

    /// Whether `launch` waits for the answer to `configurationDone` too,
    /// from what the debugger can do (its answer to `initialize`).
    ///
    /// GDB 15 starts the program at `launch`: `configurationDone` sent after
    /// it often waits until the program stops, and all that is asked next
    /// with it. GDB 16 and later start the program at `configurationDone`,
    /// which they refuse before `launch`: refused, it is sent again after
    /// it. GDB 14 starts it there too, but does not refuse it when it comes
    /// too early, and never starts the program then: it is the one that
    /// cannot cancel a request.
    pub fn configures_first(self, capabilities: &Value) -> bool {
        self == Kind::Gdb && capabilities["supportsCancelRequest"] == true
    }

    /// Whether the errors to stop at must be asked while the program is
    /// stopped. LLDB takes them while it runs, but can lock itself for good
    /// when the program throws one at that moment: it answers nothing more,
    /// not even a pause. GDB refuses, and is asked again once stopped.
    pub fn takes_errors_stopped(self) -> bool {
        self == Kind::Lldb
    }

    /// The context of what is typed in the console: an expression to
    /// evaluate (GDB would read its own commands in `repl`).
    pub fn console_context(self) -> &'static str {
        match self {
            Kind::Gdb => "watch",
            _ => "repl",
        }
    }

    /// Its name in the protocol (`adapterID`).
    fn id(self) -> &'static str {
        match self {
            Kind::Lldb => "lldb-dap",
            Kind::Gdb => "gdb",
            Kind::Debugpy => "debugpy",
            Kind::Rythme => "rythme",
            Kind::Delve => "go",
            Kind::Node => "node",
        }
    }
}

/// A debugger, ready to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    /// Which.
    pub kind: Kind,
    /// Its program.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<String>,
}

/// Why a session cannot start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// VYRON has no debugger for this language yet.
    Unsupported(Language),
    /// The debugger is not installed: its name, and how to install it.
    Missing {
        /// The debugger.
        adapter: &'static str,
        /// The command that installs it.
        install: String,
    },
    /// The same, in the container where the project runs.
    MissingThere {
        /// The debugger, or what builds the program.
        adapter: &'static str,
        /// The command that installs it there.
        install: String,
    },
    /// The virtual environment of the project no longer starts: its folder,
    /// and the command that makes it again.
    Environment {
        /// Its folder, as the person knows it.
        folder: String,
        /// The command.
        remake: String,
    },
    /// A file of an application of Facile, the web framework of Rythme:
    /// it only runs with `facile`, which has no debugger.
    Facile,
    /// A file of Rythme with tests and no program: its debugger runs the
    /// program of a file, not its tests. The command that runs them.
    RythmeTests(String),
    /// The program could not be built: the end of what the build said.
    Build(String),
    /// The build made no program to run (a library).
    NoProgram,
    /// A file of a library of Go: what to open to debug it, when it is known.
    GoLibrary {
        /// A file, as the person sees it from the folder open.
        open: Option<String>,
    },
    /// Go is too old for Delve.
    OldGo {
        /// Its version.
        has: String,
        /// The oldest that Delve takes.
        needs: String,
    },
    /// Delve is too old.
    OldDelve {
        /// The version of Go it does not know; none when it is too old for
        /// VYRON itself, whatever Go is.
        go: Option<String>,
        /// The command that installs the newest Delve.
        install: String,
    },
    /// Node is too old to run TypeScript.
    OldNode {
        /// Its version.
        has: String,
        /// The oldest that runs it.
        needs: &'static str,
    },
    /// A file that Node does not run as it is (JSX): the tool that lets it,
    /// and the command that adds it to the project.
    NodeNeeds {
        /// The tool.
        tool: &'static str,
        /// The command.
        install: String,
    },
    /// Another program is debugged on the port where Node would let the one
    /// asked for be.
    PortTaken(u16),
    /// The program to attach to no longer runs.
    Over,
    /// Something else went wrong, in a sentence.
    Other(String),
    /// The session was stopped while it got ready: the build was stopped.
    Cancelled,
}

/// Everything a session needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The debugger.
    pub adapter: Adapter,
    /// The arguments of `launch`.
    pub launch: Value,
    /// Where the debugger runs.
    pub cwd: PathBuf,
    /// The folder of what was built for this session alone: it goes with
    /// the last one that holds it.
    pub built: Option<Arc<Folder>>,
    /// The program ran before the session, and goes on after it: `launch`
    /// holds the arguments of `attach`.
    pub attached: bool,
    /// Where the debugger runs, with the program, when it is not this
    /// computer: `launch` still names the files of here.
    pub there: Option<Arc<Sides>>,
}

/// The arguments of `initialize`.
pub fn initialize_arguments(kind: Kind, locale: &str) -> Value {
    json!({
        "clientID": "vyron",
        "clientName": "VYRON",
        "adapterID": kind.id(),
        "locale": locale,
        "pathFormat": "path",
        "linesStartAt1": true,
        "columnsStartAt1": true,
        "supportsVariableType": true,
        "supportsVariablePaging": false,
        "supportsRunInTerminalRequest": false,
        "supportsStartDebuggingRequest": false,
        "supportsProgressReporting": false,
        "supportsMemoryReferences": false,
        "supportsInvalidatedEvent": true,
    })
}

/// Tells LLDB to leave the symbols of the system where they are, on the
/// Internet.
pub(crate) const NO_DOWNLOAD: &str = "?settings clear plugin.symbol-locator.debuginfod.server-urls";

/// What LLDB does before the program starts. Some systems tell it to
/// download the symbols of their libraries (Ubuntu in `/etc/lldb/lldbinit`,
/// others with `DEBUGINFOD_URLS`): the program then waits for a server far
/// away, for more than a minute when it is slow. VYRON does without them,
/// unless the person asked for them in their own file.
fn first_commands(system: &str, servers: &str, own: &str) -> Vec<&'static str> {
    let names = |file: &str| {
        let lines = file.lines().map(str::trim_start);
        lines
            .filter(|line| !line.starts_with('#'))
            .any(|line| line.contains("debuginfod"))
    };
    let told = names(system) || !servers.trim().is_empty();
    if told && !names(own) {
        vec![NO_DOWNLOAD]
    } else {
        Vec::new()
    }
}

/// The same, on this computer.
pub(crate) fn first_commands_here() -> Vec<&'static str> {
    let read = |path: PathBuf| std::fs::read_to_string(path).unwrap_or_default();
    let system = read("/etc/lldb/lldbinit".into());
    let servers = std::env::var("DEBUGINFOD_URLS").unwrap_or_default();
    // LLDB reads both, the second only under this name.
    let own = std::env::home_dir().map_or_else(String::new, |home| {
        read(home.join(".lldbinit")) + "\n" + &read(home.join(".lldbinit-lldb-dap"))
    });
    first_commands(&system, &servers, &own)
}

/// The arguments of `launch` for a program, which is given `args`.
pub fn launch_arguments(kind: Kind, program: &Path, args: &[String], cwd: &Path) -> Value {
    let cwd = plain(cwd);
    match kind {
        Kind::Lldb => json!({
            "program": program, "args": args, "cwd": cwd, "stopOnEntry": false,
            "initCommands": first_commands_here(),
        }),
        Kind::Rythme => json!({
            "program": program, "args": args, "cwd": cwd, "stopOnEntry": false,
        }),
        Kind::Gdb => json!({ "program": program, "args": args, "cwd": cwd }),
        // Without `subProcess`, the Pythons the program starts run on their
        // own: debugpy would hold each of them until it is debugged too, in
        // a session of its own, and the program would wait for ever.
        Kind::Debugpy => json!({
            "program": program, "args": args, "cwd": cwd,
            "console": "internalConsole", "justMyCode": true, "redirectOutput": true,
            "subProcess": false,
        }),
        // Already built. What the program writes comes in messages, as with
        // the others: it would be lost on the output of Delve.
        Kind::Delve => json!({
            "mode": "exec", "program": program, "args": args, "cwd": cwd,
            "stopOnEntry": false, "outputMode": "remote",
        }),
        Kind::Node => json!({ "program": program, "args": args, "cwd": cwd }),
    }
}

/// Whether a stop is that of a program just held, before anything else: GDB
/// leaves it so, and the others have it go on by themselves.
pub fn holds_first(kind: Kind, stop: &Value) -> bool {
    kind == Kind::Gdb && stop["reason"] == "attach"
}

/// What the debugger needs, from the words with which it refuses to start
/// the program, or leaves; none when they are for the person as they are.
pub fn refusal(kind: Kind, words: &str) -> Option<Problem> {
    match kind {
        Kind::Delve => crate::go::refusal(words),
        _ => None,
    }
}

/// The places LLVM and Xcode put `lldb-dap` outside `PATH`.
const LLDB_PLACES: [&str; 5] = [
    "/opt/homebrew/opt/llvm/bin/lldb-dap",
    "/usr/local/opt/llvm/bin/lldb-dap",
    "/Library/Developer/CommandLineTools/usr/bin/lldb-dap",
    "/Applications/Xcode.app/Contents/Developer/usr/bin/lldb-dap",
    "C:\\Program Files\\LLVM\\bin\\lldb-dap.exe",
];

/// The `lldb-dap` of the newest LLVM in `folder`, where Debian and Ubuntu
/// keep each version in a folder of its own, `llvm-19`.
fn newest_llvm(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .filter_map(|entry| {
            let name = entry.ok()?.file_name();
            let version: u32 = name.to_str()?.strip_prefix("llvm-")?.parse().ok()?;
            let bin = folder.join(name).join("bin");
            // It was named `lldb-vscode` before LLVM 18.
            ["lldb-dap", "lldb-vscode"]
                .map(|program| bin.join(program))
                .into_iter()
                .find(|p| p.is_file())
                .map(|p| (version, p))
        })
        .max()
        .map(|(_, program)| program)
}

/// The number of the version in the first line of `gdb --version`: `GNU gdb
/// (Ubuntu 15.1-1ubuntu1) 15.1` is 15.
fn gdb_version(line: &str) -> Option<u32> {
    let last = line.split_whitespace().last()?;
    last.split('.').next()?.parse().ok()
}

/// Whether a GDB that says this of itself speaks the protocol of the
/// debuggers: since version 14. One written another way is tried.
pub(crate) fn gdb_is_new(said: &str) -> bool {
    gdb_version(said).is_none_or(|v| v >= 14)
}

/// The same, asked to the program.
fn gdb_speaks(program: &Path) -> bool {
    let said = no_window(&mut Command::new(program))
        .arg("--version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    said.is_ok_and(|out| {
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        gdb_is_new(text.lines().next().unwrap_or_default())
    })
}

/// The debugger of compiled programs: lldb-dap, else GDB.
pub fn native() -> Result<Adapter, Problem> {
    let lldb = which("lldb-dap")
        .or_else(|| which("lldb-vscode"))
        .or_else(|| LLDB_PLACES.iter().map(PathBuf::from).find(|p| p.is_file()))
        .or_else(|| newest_llvm(Path::new("/usr/lib")));
    if let Some(program) = lldb {
        return Ok(Adapter {
            kind: Kind::Lldb,
            program,
            args: Vec::new(),
        });
    }
    if let Some(program) = which("gdb").filter(|p| gdb_speaks(p)) {
        return Ok(Adapter {
            kind: Kind::Gdb,
            program,
            args: vec!["--interpreter=dap".into(), "-q".into()],
        });
    }
    Err(Problem::Missing {
        adapter: "lldb-dap",
        install: if cfg!(target_os = "macos") {
            "xcode-select --install"
        } else if cfg!(windows) {
            "winget install LLVM.LLVM"
        } else {
            "sudo apt install lldb   # or: sudo dnf install lldb"
        }
        .to_owned(),
    })
}

/// What a Python says when it is asked for a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// It has it.
    Here,
    /// It does not.
    Missing,
    /// It does not, and the system refuses that `pip` adds to it.
    Managed,
    /// It does not start.
    Broken,
}

impl Asked {
    /// What [`QUESTION`] answers, by the code it ends with.
    pub(crate) fn of(code: Option<i32>) -> Asked {
        match code {
            Some(0) => Asked::Here,
            Some(3) => Asked::Missing,
            Some(4) => Asked::Managed,
            _ => Asked::Broken,
        }
    }
}

/// Runs the adapter of debugpy, as `-m debugpy.adapter` does, but without
/// looking for modules in the folder it runs in, that of the project: a
/// `random.py` there took the place of the one of Python, and the adapter
/// did not start. `sys` comes with Python itself, never from a file.
const DEBUGPY_ADAPTER: &str = "\
import sys
sys.path = [p for p in sys.path if p]
import runpy
runpy.run_module('debugpy.adapter', run_name='__main__', alter_sys=True)
";

/// The debugger of Python, run by this one.
pub(crate) fn debugpy_with(python: PathBuf) -> Adapter {
    Adapter {
        kind: Kind::Debugpy,
        program: python,
        args: vec!["-c".into(), DEBUGPY_ADAPTER.into()],
    }
}

/// Asks a Python whether it has the package named after it: not in the
/// folder it runs in either (see `DEBUGPY_ADAPTER`).
pub(crate) const QUESTION: &str = "\
import sys
sys.path = [p for p in sys.path if p]
import importlib.util, os, sysconfig
if importlib.util.find_spec(sys.argv[1]):
    sys.exit(0)
mark = os.path.join(sysconfig.get_path('stdlib'), 'EXTERNALLY-MANAGED')
sys.exit(4 if sys.prefix == sys.base_prefix and os.path.exists(mark) else 3)
";

/// Asks a Python whether it has a package: `debugpy`, `pytest`.
fn ask_for(python: &Path, package: &str) -> Asked {
    let code = no_window(&mut Command::new(python))
        .args(["-c", QUESTION, package])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()
        .and_then(|status| status.code());
    Asked::of(code)
}

/// A path to type in a terminal open in `top`: shorter when it is there,
/// and in quotes when it has a space.
fn typed(path: &Path, top: &Path) -> String {
    let shown = path.strip_prefix(top).unwrap_or(path).display().to_string();
    if shown.contains(' ') {
        format!("\"{shown}\"")
    } else {
        shown
    }
}

/// The commands that make a virtual environment in the project and put a
/// package there.
fn new_environment(package: &str) -> String {
    if cfg!(windows) {
        format!("python -m venv .venv; .venv\\Scripts\\python -m pip install {package}")
    } else {
        format!("python3 -m venv .venv && .venv/bin/python -m pip install {package}")
    }
}

/// The command that adds a package to the virtual environment of the
/// project.
fn add_to(environment: &Path, top: &Path, package: &str) -> String {
    // An environment made by uv has no pip.
    let by_uv = std::fs::read_to_string(environment.join("pyvenv.cfg"))
        .is_ok_and(|text| text.lines().any(|l| l.starts_with("uv =")));
    let python = typed(&python::python_in(environment), top);
    if by_uv {
        format!("uv pip install --python {python} {package}")
    } else if cfg!(windows) && python.starts_with('"') {
        // PowerShell runs what is in quotes only when told.
        format!("& {python} -m pip install {package}")
    } else {
        format!("{python} -m pip install {package}")
    }
}

/// What debugs the tests of a file of Python: the arguments of `launch` that
/// take the place of the program. pytest runs them, else `unittest` when it
/// can: it comes with Python. They run from `project`, the folder of the
/// project of the file; the terminal opens in `top`, and `there` is where
/// Python runs, when it is not this computer.
fn python_tests(
    file: &Path,
    text: &str,
    python: &Path,
    project: &Path,
    top: &Path,
    args: &[String],
    there: Option<&There>,
) -> Result<(&'static str, Vec<String>), Problem> {
    let folder = file.parent().unwrap_or(top);
    let given = args.iter().cloned();
    let mut runner = python::runner(project, text);
    if runner == python::Tests::Pytest {
        let of_there = python.to_string_lossy();
        let asked = match there {
            Some(there) => there.ask_for(&of_there, "pytest", project)?,
            None => ask_for(python, "pytest"),
        };
        if asked != Asked::Here && !python::of_unittest(text) {
            if let Some(there) = there {
                return Err(there.lacks(&of_there, "pytest", asked));
            }
            return Err(Problem::Missing {
                adapter: "pytest",
                install: match python::environment_for(folder, top) {
                    Some(environment) => add_to(&environment, top, "pytest"),
                    None if asked == Asked::Managed => new_environment("pytest debugpy"),
                    None => format!("{} -m pip install pytest", python::COMMAND),
                },
            });
        }
        if asked != Asked::Here {
            runner = python::Tests::Unittest;
        }
    }
    // Which test runs, and what it writes, is told as it runs.
    Ok(match runner {
        python::Tests::Pytest => {
            let own = ["-v", "-s"].map(str::to_owned).into_iter();
            let file = plain(file).to_string_lossy().into_owned();
            ("pytest", own.chain([file]).chain(given).collect())
        }
        python::Tests::Unittest => {
            let dir = folder.strip_prefix(project).unwrap_or(Path::new(""));
            let dir = dir.to_string_lossy().replace('\\', "/");
            let name = file.file_name().and_then(|n| n.to_str());
            let words = python::unittest_words(project, &dir, name, None);
            // Without `-m unittest`, which `module` says.
            ("unittest", words.into_iter().skip(2).chain(given).collect())
        }
    })
}

/// The debugger of Python for a file of `folder`, and the Python that runs
/// it: that of the environment of the project when it has one, else that of
/// the computer. debugpy may come from either: it does not need to be in
/// the environment.
pub fn debugpy(folder: &Path, top: &Path) -> Result<(Adapter, PathBuf), Problem> {
    let environment = python::environment_for(folder, top);
    let adapter = debugpy_with;
    let missing = |install: String| Problem::Missing {
        adapter: "debugpy",
        install,
    };
    let of_computer = python::of_computer();
    if let Some(environment) = environment {
        let own = python::python_in(&environment);
        match ask_for(&own, "debugpy") {
            Asked::Here => return Ok((adapter(own.clone()), own)),
            Asked::Broken => {
                let folder = typed(&environment, top);
                let python = if cfg!(windows) { "python" } else { "python3" };
                return Err(Problem::Environment {
                    remake: format!("{python} -m venv --clear {folder}"),
                    folder,
                });
            }
            Asked::Missing | Asked::Managed => {}
        }
        return match of_computer {
            Some(other) if ask_for(&other, "debugpy") == Asked::Here => Ok((adapter(other), own)),
            _ => Err(missing(add_to(&environment, top, "debugpy"))),
        };
    }
    let no_python = || Problem::Missing {
        adapter: "Python",
        install: if cfg!(any(windows, target_os = "macos")) {
            "https://www.python.org/downloads/"
        } else {
            "sudo apt install python3 python3-venv   # or: sudo dnf install python3"
        }
        .to_owned(),
    };
    let own = of_computer.ok_or_else(no_python)?;
    match ask_for(&own, "debugpy") {
        Asked::Here => Ok((adapter(own.clone()), own)),
        Asked::Missing if cfg!(windows) => Err(missing("python -m pip install debugpy".to_owned())),
        Asked::Missing => Err(missing("python3 -m pip install debugpy".to_owned())),
        Asked::Managed => Err(missing(new_environment("debugpy"))),
        // On Windows, the stub that opens the Store.
        Asked::Broken => Err(no_python()),
    }
}

/// What installs Rythme, but on Windows.
pub(crate) const RYTHME_FOR_UNIX: &str =
    "curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh";

/// The debugger of Rythme: the language brings its own.
pub fn rythme() -> Result<Adapter, Problem> {
    let Some(program) = which("rythme") else {
        return Err(Problem::Missing {
            adapter: "Rythme",
            install: if cfg!(windows) {
                "powershell -c \"irm https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.ps1 | iex\""
            } else {
                RYTHME_FOR_UNIX
            }
            .to_owned(),
        });
    };
    Ok(Adapter {
        kind: Kind::Rythme,
        program,
        args: vec!["dap".into()],
    })
}

/// Whether a file of Rythme only runs with Facile: the application, or
/// its tests. Its other files may be programs of their own.
fn in_facile(file: &Path, top: Option<&Path>) -> bool {
    vyron_core::facile::app_folder(file, top).is_some_and(|folder| {
        file == folder.join("app.ry") || file.starts_with(folder.join("tests"))
    })
}

/// The nearest folder above a file, inside `top`, that holds `marker`.
pub fn root_with(file: &Path, marker: &str, top: Option<&Path>) -> Option<PathBuf> {
    let mut at = file.parent();
    while let Some(dir) = at {
        if top.is_some_and(|top| !dir.starts_with(top)) {
            break;
        }
        if dir.join(marker).is_file() {
            return Some(dir.to_path_buf());
        }
        at = dir.parent();
    }
    None
}

/// Whether VYRON debugs programs of this language.
pub fn debugs(language: Language) -> bool {
    matches!(
        language,
        Language::Rust
            | Language::C
            | Language::Cpp
            | Language::Python
            | Language::Rythme
            | Language::Go
            | Language::JavaScript
            | Language::TypeScript
    )
}

/// The program a file belongs to, known before it is built: what the person
/// asks of it (its arguments) is kept under this name. Any file of a package
/// of Rust or of Go stands for its program; elsewhere, a file is its program.
pub fn program_of(file: &Path, language: Language, top: Option<&Path>) -> PathBuf {
    if language == Language::Go {
        return crate::go::program_of(file);
    }
    if language != Language::Rust {
        return file.to_path_buf();
    }
    let Some(root) = root_with(file, "Cargo.toml", top) else {
        return file.to_path_buf();
    };
    let own = ["src/bin", "examples", "tests", "benches"];
    if own.iter().any(|dir| file.starts_with(root.join(dir))) {
        return file.to_path_buf();
    }
    let main = root.join("src").join("main.rs");
    if main.is_file() { main } else { root }
}

/// Gets ready to debug a file, whose program is given `args`: finds the
/// debugger and builds what must be built, telling on `say` what the build
/// writes. Blocks: run it on a thread of its own. When `cancel` becomes true,
/// the build is stopped and [`Problem::Cancelled`] comes back.
pub fn prepare(
    file: &Path,
    language: Language,
    top: Option<&Path>,
    args: &[String],
    say: &mut dyn FnMut(String),
    cancel: &AtomicBool,
) -> Result<Plan, Problem> {
    ready(file, language, top, args, None, say, cancel)
}

/// The same for a project that runs in another place: the debugger, what
/// builds the program and the program itself are those of there.
pub fn prepare_there(
    file: &Path,
    language: Language,
    top: Option<&Path>,
    args: &[String],
    sides: Arc<Sides>,
    say: &mut dyn FnMut(String),
    cancel: &AtomicBool,
) -> Result<Plan, Problem> {
    let there = There {
        sides: &sides,
        cancel,
    };
    let mut plan = ready(file, language, top, args, Some(&there), say, cancel)?;
    if plan.adapter.kind == Kind::Lldb {
        // A container does not let it: LLDB would not start the program.
        plan.launch["disableASLR"] = json!(false);
        plan.launch["initCommands"] = json!([NO_DOWNLOAD]);
    }
    plan.there = Some(sides);
    Ok(plan)
}

fn ready(
    file: &Path,
    language: Language,
    top: Option<&Path>,
    args: &[String],
    there: Option<&There>,
    say: &mut dyn FnMut(String),
    cancel: &AtomicBool,
) -> Result<Plan, Problem> {
    let folder = file.parent().unwrap_or(file).to_path_buf();
    match language {
        Language::Rust => {
            let adapter = there.map_or_else(native, |there| there.native(&folder))?;
            let root = root_with(file, "Cargo.toml", top).unwrap_or(folder);
            let place = rust::place(file, top);
            let what = rust_what(file, place.as_ref());
            let program = cargo_build(&root, file, &what, there, say, cancel)?;
            // Tests run in the folder of their package, as `cargo test` has
            // them do, one after the other: a stop in one is not mixed with
            // the others. What they write is shown as they run.
            let (cwd, args) = match what {
                RustWhat::Tests { module, .. } => {
                    let mut all = args.to_vec();
                    if place.as_ref().is_some_and(|p| p.harness) {
                        let has = |start: &str| args.iter().any(|a| a.starts_with(start));
                        for own in ["--nocapture", "--test-threads=1"] {
                            if !has(own.split('=').next().unwrap_or(own)) {
                                all.push(own.to_owned());
                            }
                        }
                        // The words given choose the tests; else, the file.
                        if args.iter().all(|a| a.starts_with('-')) {
                            all.extend(module);
                        }
                    }
                    (root, all)
                }
                _ => (top.map(Path::to_path_buf).unwrap_or(root), args.to_vec()),
            };
            Ok(Plan {
                launch: launch_arguments(adapter.kind, &program, &args, &cwd),
                adapter,
                cwd,
                built: None,
                attached: false,
                there: None,
            })
        }
        Language::C | Language::Cpp => {
            let adapter = there.map_or_else(native, |there| there.native(&folder))?;
            let cpp = language == Language::Cpp;
            let program = match there {
                Some(there) => there.compile(file, cpp, say)?,
                None => compile(file, cpp, say, cancel)?,
            };
            Ok(Plan {
                launch: launch_arguments(adapter.kind, &program, args, &folder),
                adapter,
                cwd: folder,
                built: None,
                attached: false,
                there: None,
            })
        }
        Language::Rythme if in_facile(file, top) => Err(Problem::Facile),
        Language::Python => {
            let top = top.map_or_else(|| folder.clone(), Path::to_path_buf);
            let (adapter, python) = match there {
                Some(there) => {
                    let (adapter, python) = there.debugpy(&folder, &top)?;
                    (adapter, PathBuf::from(python))
                }
                None => debugpy(&folder, &top)?,
            };
            let text = match python::is_test_file(file) {
                true => std::fs::read_to_string(file).unwrap_or_default(),
                false => String::new(),
            };
            let tests = python::has_tests(&text);
            // Tests import what they test from the folder of their project.
            let cwd = match tests {
                true => python::tests_run_in(file, &top),
                false => top.clone(),
            };
            let mut launch = launch_arguments(adapter.kind, file, args, &cwd);
            if tests {
                let (module, args) = python_tests(file, &text, &python, &cwd, &top, args, there)?;
                launch["module"] = json!(module);
                launch["args"] = json!(args);
                if let Some(launch) = launch.as_object_mut() {
                    launch.remove("program");
                }
            }
            launch["python"] = json!([python]);
            Ok(Plan {
                launch,
                adapter,
                cwd,
                built: None,
                attached: false,
                there: None,
            })
        }
        Language::Rythme => {
            let runs = vyron_core::rythme::runs(&std::fs::read_to_string(file).unwrap_or_default());
            if runs.program.is_none() && !runs.tests.is_empty() {
                let file = typed(file, top.unwrap_or(&folder));
                return Err(Problem::RythmeTests(format!("rythme test {file}")));
            }
            let adapter = there.map_or_else(rythme, |there| there.rythme(&folder))?;
            let cwd = top.map_or(folder, Path::to_path_buf);
            Ok(Plan {
                launch: launch_arguments(adapter.kind, file, args, &cwd),
                adapter,
                cwd,
                built: None,
                attached: false,
                there: None,
            })
        }
        Language::Go => crate::go::prepare(file, top, args, there, say, cancel),
        Language::JavaScript | Language::TypeScript => crate::node::prepare(file, top, args, there),
        other => Err(Problem::Unsupported(other)),
    }
}

/// Runs a build, telling each line of its error output, and gives its
/// standard output, as lines. Stops it as soon as `cancel` is true.
pub fn run_build(
    mut command: Command,
    say: &mut dyn FnMut(String),
    cancel: &AtomicBool,
) -> Result<Vec<String>, Problem> {
    if cancel.load(Ordering::Relaxed) {
        return Err(Problem::Cancelled);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    no_window(&mut command);
    // A group of its own: what the build starts (build scripts, the
    // compiler) stops with it.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let (mut child, _tie) =
        process::start(&mut command).map_err(|e| Problem::Other(e.to_string()))?;
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        return Err(Problem::Other("its pipes could not be opened".into()));
    };
    // Both outputs are read on threads: this one watches for `cancel`.
    let (sender, lines) = std::sync::mpsc::channel::<(bool, String)>();
    let read = read_lines("vyron-build-stderr", stderr, true, sender.clone())
        .and_then(|()| read_lines("vyron-build-stdout", stdout, false, sender));
    if let Err(e) = read {
        // A computer that cannot start a thread: the build is not left
        // running unread.
        kill_tree(&mut child);
        return Err(Problem::Other(e.to_string()));
    }
    let mut out = Vec::new();
    let mut tail: Vec<String> = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            kill_tree(&mut child);
            return Err(Problem::Cancelled);
        }
        match lines.recv_timeout(Duration::from_millis(50)) {
            Ok((true, line)) => {
                tail.push(line.clone());
                if tail.len() > 30 {
                    tail.remove(0);
                }
                say(line);
            }
            Ok((false, line)) => out.push(line),
            Err(RecvTimeoutError::Timeout) => {}
            // Both outputs are closed: the build ended.
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            kill_tree(&mut child);
            return Err(Problem::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(Problem::Other(e.to_string())),
        }
    };
    if !status.success() {
        return Err(Problem::Build(tail.join("\n")));
    }
    Ok(out)
}

/// Sends each line of an output, marked as errors or not, from a thread
/// of its own; an error when the system cannot start one.
fn read_lines(
    name: &str,
    from: impl std::io::Read + Send + 'static,
    errors: bool,
    to: std::sync::mpsc::Sender<(bool, String)>,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            for line in BufReader::new(from).lines().map_while(Result::ok) {
                if to.send((errors, line)).is_err() {
                    return;
                }
            }
        })
        .map(drop)
}

/// What a file of Rust is debugged as.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RustWhat {
    /// The program of its package, or its own.
    Program,
    /// The example of this name, that Cargo builds only when asked.
    Example(String),
    /// Tests: the options of `cargo test` that build them, and the module of
    /// the file, when they hold others.
    Tests {
        build: Vec<String>,
        module: Option<String>,
    },
}

/// What a file of Rust is debugged as: its tests when it is a file of tests,
/// or a part of a library that has some and no program.
fn rust_what(file: &Path, place: Option<&rust::Place>) -> RustWhat {
    let Some(place) = place else {
        return RustWhat::Program;
    };
    let tests = |build: &[&str]| RustWhat::Tests {
        build: build.iter().map(|w| (*w).to_owned()).collect(),
        module: (!place.module.is_empty()).then(|| format!("{}::", place.module.join("::"))),
    };
    let src = place.folder.join("src");
    let has_program = src.join("main.rs").is_file()
        || src.join("bin").is_dir()
        || rust::has_programs(&place.folder);
    match &place.target {
        Target::Test(name) => tests(&["--test", name]),
        Target::Example(name) => RustWhat::Example(name.clone()),
        Target::Main if !has_program => {
            let text = std::fs::read_to_string(file).unwrap_or_default();
            match rust::has_tests(&text) {
                true => tests(&["--lib"]),
                false => RustWhat::Program,
            }
        }
        _ => RustWhat::Program,
    }
}

/// Builds a Cargo project for debugging and gives its program.
fn cargo_build(
    root: &Path,
    file: &Path,
    what: &RustWhat,
    there: Option<&There>,
    say: &mut dyn FnMut(String),
    cancel: &AtomicBool,
) -> Result<PathBuf, Problem> {
    let mut words = match what {
        RustWhat::Program => vec!["build"],
        RustWhat::Example(name) => vec!["build", "--example", name],
        RustWhat::Tests { build, .. } => {
            let build = build.iter().map(String::as_str);
            ["test", "--no-run"].into_iter().chain(build).collect()
        }
    };
    words.push("--message-format=json-render-diagnostics");
    let messages: Vec<Value> = match there {
        Some(there) => there.cargo(&words, root, say)?,
        None => {
            let cargo = which("cargo").ok_or(Problem::Missing {
                adapter: "cargo",
                install: "https://rustup.rs".to_owned(),
            })?;
            let mut command = Command::new(cargo);
            command.args(&words).current_dir(plain(root));
            let lines = run_build(command, say, cancel)?;
            let read = lines.iter().map(|l| serde_json::from_str(l));
            read.filter_map(Result::ok).collect()
        }
    };
    match what {
        RustWhat::Program => pick_executable(&messages, file),
        // Only what was asked has a program: a library has none, and the
        // programs of a package, built for its tests, are not tests.
        RustWhat::Example(_) => built(&messages, |m| is_kind(m, "example")),
        RustWhat::Tests { .. } => built(&messages, |m| m["profile"]["test"] == true),
    }
    .ok_or(Problem::NoProgram)
}

/// Whether what Cargo built is of a kind: `bin`, `example`.
fn is_kind(message: &Value, kind: &str) -> bool {
    let kinds = message["target"]["kind"].as_array();
    kinds.is_some_and(|k| k.iter().any(|k| k == kind))
}

/// The first program that Cargo built among those wanted.
fn built(messages: &[Value], wanted: impl Fn(&Value) -> bool) -> Option<PathBuf> {
    let mut artifacts = messages
        .iter()
        .filter(|m| m["reason"] == "compiler-artifact");
    artifacts.find_map(|m| {
        let program = m["executable"].as_str().filter(|_| wanted(m))?;
        Some(PathBuf::from(program))
    })
}

/// The program to debug among what Cargo built: the one whose source is
/// the file, else one of the package of the file, else the first.
pub fn pick_executable(messages: &[Value], file: &Path) -> Option<PathBuf> {
    let programs: Vec<(PathBuf, PathBuf, PathBuf)> = messages
        .iter()
        .filter(|m| m["reason"] == "compiler-artifact")
        .filter(|m| is_kind(m, "bin"))
        .filter_map(|m| {
            let exe = PathBuf::from(m["executable"].as_str()?);
            let src = PathBuf::from(m["target"]["src_path"].as_str().unwrap_or_default());
            let manifest = PathBuf::from(m["manifest_path"].as_str().unwrap_or_default());
            Some((exe, src, manifest.parent()?.to_path_buf()))
        })
        .collect();
    // Cargo names its files from the folder it runs in: on Windows, without
    // the mark that the file has.
    let file = unmarked(file);
    programs
        .iter()
        .find(|(_, src, _)| unmarked(src) == file)
        .or_else(|| {
            programs
                .iter()
                .find(|(_, _, dir)| file.starts_with(unmarked(dir)))
        })
        .or_else(|| programs.first())
        .map(|(exe, _, _)| exe.clone())
}

/// The name of the folder of what a file is compiled to: two files of the
/// same name never meet.
pub(crate) fn own_name(file: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    file.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Compiles a C or C++ file for debugging, into a folder of VYRON.
fn compile(
    file: &Path,
    cpp: bool,
    say: &mut dyn FnMut(String),
    cancel: &AtomicBool,
) -> Result<PathBuf, Problem> {
    let names: &[&str] = if cpp {
        &["c++", "clang++", "g++"]
    } else {
        &["cc", "clang", "gcc"]
    };
    let compiler = names
        .iter()
        .find_map(|n| which(n))
        .ok_or(Problem::Missing {
            adapter: if cpp { "c++" } else { "cc" },
            install: if cfg!(target_os = "macos") {
                "xcode-select --install"
            } else if cfg!(windows) {
                // GCC, with a GDB that goes with it.
                "winget install BrechtSanders.WinLibs.POSIX.UCRT"
            } else {
                "sudo apt install build-essential   # or: sudo dnf install gcc-c++"
            }
            .to_owned(),
        })?;
    let folder = std::env::temp_dir()
        .join("vyron-debug")
        .join(own_name(file));
    std::fs::create_dir_all(&folder).map_err(|e| Problem::Other(e.to_string()))?;
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "program".into());
    let program = folder.join(format!("{stem}{}", std::env::consts::EXE_SUFFIX));
    say(format!(
        "{} -g -O0 {} -o {}",
        compiler.display(),
        file.display(),
        program.display()
    ));
    let mut command = Command::new(compiler);
    command
        .arg("-g")
        .arg("-O0")
        .arg(file)
        .arg("-o")
        .arg(&program);
    if let Some(dir) = file.parent() {
        command.current_dir(plain(dir));
    }
    run_build(command, say, cancel)?;
    Ok(program)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_cargo_built_for_a_file() {
        let artifact = |name: &str, src: &str, manifest: &str, kind: &str| {
            json!({
                "reason": "compiler-artifact",
                "manifest_path": manifest,
                "target": { "kind": [kind], "src_path": src, "name": name },
                "executable": if kind == "bin" { json!(format!("/w/target/debug/{name}")) } else { Value::Null },
            })
        };
        let messages = vec![
            artifact("core", "/w/core/src/lib.rs", "/w/core/Cargo.toml", "lib"),
            artifact("app", "/w/app/src/main.rs", "/w/app/Cargo.toml", "bin"),
            artifact("tool", "/w/tool/src/main.rs", "/w/tool/Cargo.toml", "bin"),
            artifact(
                "extra",
                "/w/tool/src/bin/extra.rs",
                "/w/tool/Cargo.toml",
                "bin",
            ),
            json!({ "reason": "build-finished", "success": true }),
        ];
        let exe = |file: &str| pick_executable(&messages, Path::new(file));
        assert_eq!(
            exe("/w/tool/src/bin/extra.rs"),
            Some("/w/target/debug/extra".into())
        );
        assert_eq!(
            exe("/w/tool/src/lib.rs"),
            Some("/w/target/debug/tool".into())
        );
        assert_eq!(
            exe("/w/core/src/lib.rs"),
            Some("/w/target/debug/app".into())
        );
        // The file has the mark of the paths of the disk, Cargo writes none.
        #[cfg(windows)]
        for (file, name) in [(r"src\bin\two.rs", "two"), (r"src\other.rs", "one")] {
            let messages = [
                artifact("one", r"C:\w\src\main.rs", r"C:\w\Cargo.toml", "bin"),
                artifact("two", r"C:\w\src\bin\two.rs", r"C:\w\Cargo.toml", "bin"),
            ];
            let file = Path::new(r"\\?\C:\w").join(file);
            let exe = pick_executable(&messages, &file);
            assert_eq!(exe, Some(format!("/w/target/debug/{name}").into()));
        }
        assert_eq!(pick_executable(&messages[..1], Path::new("/w/a.rs")), None);
    }

    #[test]
    fn the_root_of_a_project() {
        let dir = std::env::temp_dir().join(format!("vyron-dap-root-{}", std::process::id()));
        let src = dir.join("app/src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(dir.join("app/Cargo.toml"), "[package]").unwrap();
        let file = src.join("main.rs");
        assert_eq!(root_with(&file, "Cargo.toml", None), Some(dir.join("app")));
        assert_eq!(root_with(&file, "Cargo.toml", Some(&src)), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_build_stops_when_the_session_stops() {
        // A build that would take a minute, and that started a program
        // that would write a file after a second.
        let late = std::env::temp_dir().join(format!("vyron-dap-late-{}", std::process::id()));
        let _ = std::fs::remove_file(&late);
        let command = if cfg!(windows) {
            let mut c = Command::new("ping");
            c.args(["-n", "60", "127.0.0.1"]);
            c
        } else {
            let mut c = Command::new("sh");
            c.arg("-c").arg(format!(
                "(sleep 1; echo late > '{}') & sleep 60",
                late.display()
            ));
            c
        };
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            stop.store(true, Ordering::Relaxed);
        });
        let start = std::time::Instant::now();
        let result = run_build(command, &mut |_| {}, &cancel);
        assert_eq!(result, Err(Problem::Cancelled));
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{:?}",
            start.elapsed()
        );
        // What the build started stopped with it.
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!late.exists(), "a program of the build went on");
        // Asked to stop before it starts: it never starts.
        let result = run_build(Command::new("vyron-no-such-build"), &mut |_| {}, &cancel);
        assert_eq!(result, Err(Problem::Cancelled));
    }

    #[test]
    fn an_application_of_facile_is_not_debugged() {
        let dir = std::env::temp_dir().join(format!("vyron-dap-facile-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        std::fs::write(dir.join("app.ry"), "app(\"Shop\")\n").unwrap();
        for file in ["app.ry", "tests/a_test.ry"] {
            let plan = prepare(
                &dir.join(file),
                Language::Rythme,
                Some(&dir),
                &[],
                &mut |_| {},
                &AtomicBool::new(false),
            );
            assert_eq!(plan.err(), Some(Problem::Facile), "{file}");
        }
        assert!(!in_facile(&dir.join("tool.ry"), Some(&dir)));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_of_rythme_with_tests_alone_says_how_to_run_them() {
        let dir = std::env::temp_dir().join(format!("vyron-dap-ry-tests-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        let file = dir.join("tests").join("a_test.ry");
        std::fs::write(&file, "use shop/cart\n\ntest \"empty\" = assert(true)\n").unwrap();
        let plan = prepare(
            &file,
            Language::Rythme,
            Some(&dir),
            &[],
            &mut |_| {},
            &AtomicBool::new(false),
        );
        let shown = Path::new("tests").join("a_test.ry");
        let command = format!("rythme test {}", shown.display());
        assert_eq!(plan.err(), Some(Problem::RythmeTests(command)));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_file_of_rust_is_debugged_as_its_program_or_its_tests() {
        let dir = std::env::temp_dir().join(format!("vyron-dap-what-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"shop\"\n").unwrap();
        std::fs::write(dir.join("src/cart.rs"), "#[test]\nfn a() {}\n").unwrap();
        std::fs::write(dir.join("src/price.rs"), "fn a() {}\n").unwrap();
        let what = |file: &str| {
            let file = dir.join(file);
            rust_what(&file, rust::place(&file, Some(&dir)).as_ref())
        };
        let tests = |build: &[&str], module: Option<&str>| RustWhat::Tests {
            build: build.iter().map(|w| (*w).to_owned()).collect(),
            module: module.map(str::to_owned),
        };
        assert_eq!(what("src/cart.rs"), tests(&["--lib"], Some("cart::")));
        assert_eq!(what("src/price.rs"), RustWhat::Program, "nothing to run");
        assert_eq!(what("tests/buy.rs"), tests(&["--test", "buy"], None));
        assert_eq!(what("examples/a.rs"), RustWhat::Example("a".into()));
        // With a program, the files of the package are of it.
        std::fs::write(dir.join("src/main.rs"), "").unwrap();
        assert_eq!(what("src/cart.rs"), RustWhat::Program);
        std::fs::remove_dir_all(&dir).unwrap();
        // The program of the package, built for the tests, is not one.
        let artifact = |test: bool, program: &str| {
            json!({
                "reason": "compiler-artifact", "profile": { "test": test },
                "target": { "kind": ["bin"] }, "executable": program,
            })
        };
        let messages = [artifact(false, "/w/shop"), artifact(true, "/w/buy-1")];
        let found = built(&messages, |m| m["profile"]["test"] == true);
        assert_eq!(found, Some("/w/buy-1".into()));
    }

    /// On Ubuntu 26.04, LLDB waited for the symbols of the C library, that
    /// it downloaded, before each program.
    #[test]
    fn lldb_does_not_wait_for_symbols_far_away() {
        let ubuntu = "# System-wide LLDB initialization file.\n\n\
            settings set plugin.symbol-locator.debuginfod.server-urls https://debuginfod.ubuntu.com/\n";
        assert_eq!(first_commands(ubuntu, "", ""), [NO_DOWNLOAD]);
        assert_eq!(
            first_commands("", "https://debuginfod.example.com/", ""),
            [NO_DOWNLOAD]
        );
        // Nothing asks for them, or the person does.
        assert!(first_commands("", " ", "").is_empty());
        assert!(first_commands("# debuginfod\n", "", "").is_empty());
        let own = "settings set plugin.symbol-locator.debuginfod.timeout 5\n";
        assert!(first_commands(ubuntu, "", own).is_empty());
    }

    #[test]
    fn what_launch_says() {
        let args = ["two words".to_owned()];
        let a = launch_arguments(Kind::Debugpy, Path::new("/p/a.py"), &args, Path::new("/p"));
        assert_eq!(a["program"], "/p/a.py");
        assert_eq!(a["console"], "internalConsole");
        assert_eq!(a["subProcess"], false);
        for kind in [
            Kind::Lldb,
            Kind::Gdb,
            Kind::Debugpy,
            Kind::Rythme,
            Kind::Delve,
        ] {
            let launch = launch_arguments(kind, Path::new("/p/a"), &args, Path::new("/p"));
            assert_eq!(launch["args"], json!(["two words"]), "{kind:?}");
        }
        let b = launch_arguments(Kind::Lldb, Path::new("/p/a"), &[], Path::new("/p"));
        assert_eq!(b["stopOnEntry"], false);
        assert_eq!(initialize_arguments(Kind::Gdb, "fr")["adapterID"], "gdb");
    }

    #[test]
    fn the_files_of_a_package_share_its_program() {
        let dir = std::env::temp_dir().join(format!("vyron-dap-program-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src/bin")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]").unwrap();
        let of = |file: &str| program_of(&dir.join(file), Language::Rust, Some(&dir));
        assert_eq!(of("src/lib.rs"), dir, "a program without a name yet");
        std::fs::write(dir.join("src/main.rs"), "").unwrap();
        assert_eq!(of("src/main.rs"), dir.join("src/main.rs"));
        assert_eq!(of("src/shop/stock.rs"), dir.join("src/main.rs"));
        assert_eq!(of("src/bin/extra.rs"), dir.join("src/bin/extra.rs"));
        let python = dir.join("src/a.py");
        assert_eq!(program_of(&python, Language::Python, Some(&dir)), python);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_newest_debugger_of_the_system_is_chosen() {
        let dir = std::env::temp_dir().join(format!("vyron-dap-llvm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (folder, program) in [
            ("llvm-9/bin", "lldb-vscode"),
            ("llvm-21/bin", "lldb-dap"),
            ("llvm-22/bin", "clang"),
        ] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
            std::fs::write(dir.join(folder).join(program), "").unwrap();
        }
        assert_eq!(newest_llvm(&dir), Some(dir.join("llvm-21/bin/lldb-dap")));
        assert_eq!(newest_llvm(&dir.join("llvm-9")), None);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(newest_llvm(&dir), None);
        // GDB speaks the protocol since its version 14.
        let versions = [
            ("GNU gdb (Ubuntu 15.1-1ubuntu1~24.04.1) 15.1", Some(15)),
            (
                "GNU gdb (GDB) Red Hat Enterprise Linux 10.2-13.el9",
                Some(10),
            ),
            ("something else", None),
        ];
        for (line, version) in versions {
            assert_eq!(gdb_version(line), version, "{line}");
        }
    }

    /// A project of Python with a virtual environment, named `.venv`.
    fn python_project(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vyron-dap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let environment = dir.join(".venv");
        let own = python::python_in(&environment);
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(environment.join("pyvenv.cfg"), "version = 3.14\n").unwrap();
        (dir, own)
    }

    #[test]
    fn a_broken_environment_is_told_with_how_to_make_it_again() {
        let (dir, own) = python_project("broken");
        let broken = |problem: Option<Problem>| match problem {
            Some(Problem::Environment { folder, remake }) => {
                assert_eq!(folder, ".venv");
                assert!(remake.ends_with(" -m venv --clear .venv"), "{remake}");
            }
            other => panic!("{other:?}"),
        };
        // Its Python is gone, as after an update of the system.
        let plan = prepare(
            &dir.join("a.py"),
            Language::Python,
            Some(&dir),
            &[],
            &mut |_| {},
            &AtomicBool::new(false),
        );
        broken(plan.err());
        // It is there, and is not a program.
        std::fs::write(&own, "nothing").unwrap();
        broken(debugpy(&dir, &dir).err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn an_environment_without_debugpy_borrows_it_or_says_how_to_add_it() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, own) = python_project("bare");
        // A Python that says it lacks debugpy.
        std::fs::write(&own, "#!/bin/sh\nexit 3\n").unwrap();
        std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A program that another test starts right now may hold the file
        // open for writing: it cannot run until then.
        while Command::new(&own).status().is_err() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for (config, command) in [
            (
                "version = 3.14\n",
                ".venv/bin/python -m pip install debugpy",
            ),
            (
                "uv = 0.9.0\n",
                "uv pip install --python .venv/bin/python debugpy",
            ),
        ] {
            std::fs::write(dir.join(".venv/pyvenv.cfg"), config).unwrap();
            match debugpy(&dir, &dir) {
                // That of the computer debugs the Python of the project.
                Ok((adapter, python)) => {
                    assert_eq!(python, own);
                    assert_ne!(adapter.program, own);
                }
                Err(problem) => assert_eq!(
                    problem,
                    Problem::Missing {
                        adapter: "debugpy",
                        install: command.to_owned()
                    }
                ),
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_path_is_shown_as_it_is_typed_in_the_project() {
        let top = Path::new("shop");
        assert_eq!(typed(&top.join("venv"), top), "venv");
        assert_eq!(typed(Path::new("my envs"), top), "\"my envs\"");
    }
}
