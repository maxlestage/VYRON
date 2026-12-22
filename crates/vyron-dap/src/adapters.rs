//! Which debugger goes with which language, how to start it, and how to
//! get the program it debugs: built with Cargo for Rust, compiled with the
//! C compiler for a C or C++ file, as it is for Python and Rythme.

use crate::{Value, json};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;
use vyron_core::Language;
use vyron_core::process::which;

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
}

impl Kind {
    /// Its name, for the person.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Lldb => "lldb-dap",
            Kind::Gdb => "GDB",
            Kind::Debugpy => "debugpy",
            Kind::Rythme => "Rythme",
        }
    }

    /// Whether `launch` waits for the breakpoints: GDB 15 starts the program
    /// as soon as it is asked, so it is asked once they are set; GDB 16 and
    /// later start it at `configurationDone`, which they refuse before
    /// `launch`, so `launch` goes between the two. The others are asked at
    /// once, and set the breakpoints when they say they are ready
    /// (`initialized`).
    pub fn launches_last(self) -> bool {
        self == Kind::Gdb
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
        install: &'static str,
    },
    /// A file of an application of Facile, the web framework of Rythme:
    /// it only runs with `facile`, which has no debugger.
    Facile,
    /// The program could not be built: the end of what the build said.
    Build(String),
    /// The build made no program to run (a library).
    NoProgram,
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

/// The arguments of `launch` for a program.
pub fn launch_arguments(kind: Kind, program: &Path, cwd: &Path) -> Value {
    match kind {
        Kind::Lldb | Kind::Rythme => json!({
            "program": program, "args": [], "cwd": cwd, "stopOnEntry": false,
        }),
        Kind::Gdb => json!({ "program": program, "args": [], "cwd": cwd }),
        Kind::Debugpy => json!({
            "program": program, "args": [], "cwd": cwd,
            "console": "internalConsole", "justMyCode": true, "redirectOutput": true,
        }),
    }
}

/// The places LLVM and Xcode put `lldb-dap` outside `PATH`.
const LLDB_PLACES: [&str; 6] = [
    "/opt/homebrew/opt/llvm/bin/lldb-dap",
    "/usr/local/opt/llvm/bin/lldb-dap",
    "/Library/Developer/CommandLineTools/usr/bin/lldb-dap",
    "/Applications/Xcode.app/Contents/Developer/usr/bin/lldb-dap",
    "/usr/lib/llvm-19/bin/lldb-dap",
    "/usr/lib/llvm-18/bin/lldb-dap",
];

/// The debugger of compiled programs: lldb-dap, else GDB.
pub fn native() -> Result<Adapter, Problem> {
    let lldb = which("lldb-dap")
        .or_else(|| which("lldb-vscode"))
        .or_else(|| LLDB_PLACES.iter().map(PathBuf::from).find(|p| p.is_file()));
    if let Some(program) = lldb {
        return Ok(Adapter {
            kind: Kind::Lldb,
            program,
            args: Vec::new(),
        });
    }
    if let Some(program) = which("gdb") {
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
        },
    })
}

/// The interpreter of Python.
fn python() -> Option<PathBuf> {
    if cfg!(windows) {
        which("python").or_else(|| which("py"))
    } else {
        which("python3").or_else(|| which("python"))
    }
}

/// The debugger of Python: debugpy, run by the interpreter of the machine.
pub fn debugpy() -> Result<Adapter, Problem> {
    let missing = Problem::Missing {
        adapter: "debugpy",
        install: "python3 -m pip install debugpy",
    };
    let Some(program) = python() else {
        return Err(missing);
    };
    let installed = Command::new(&program)
        .args(["-c", "import debugpy"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !installed {
        return Err(missing);
    }
    Ok(Adapter {
        kind: Kind::Debugpy,
        program,
        args: vec!["-m".into(), "debugpy.adapter".into()],
    })
}

/// The debugger of Rythme: the language brings its own.
pub fn rythme() -> Result<Adapter, Problem> {
    let Some(program) = which("rythme") else {
        return Err(Problem::Missing {
            adapter: "Rythme",
            install: if cfg!(windows) {
                "powershell -c \"irm https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.ps1 | iex\""
            } else {
                "curl -fsSL https://pub-557c67d3ac8344c8a14acaf22f106562.r2.dev/install.sh | sh"
            },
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

/// Gets ready to debug a file: finds the debugger and builds what must be
/// built, telling on `say` what the build writes. Blocks: run it on a
/// thread of its own. When `cancel` becomes true, the build is stopped
/// and [`Problem::Cancelled`] comes back.
pub fn prepare(
    file: &Path,
    language: Language,
    top: Option<&Path>,
    say: &mut dyn FnMut(String),
    cancel: &AtomicBool,
) -> Result<Plan, Problem> {
    let folder = file.parent().unwrap_or(file).to_path_buf();
    match language {
        Language::Rust => {
            let adapter = native()?;
            let root = root_with(file, "Cargo.toml", top).unwrap_or(folder);
            let program = cargo_build(&root, file, say, cancel)?;
            let cwd = top.map(Path::to_path_buf).unwrap_or(root);
            Ok(Plan {
                launch: launch_arguments(adapter.kind, &program, &cwd),
                adapter,
                cwd,
            })
        }
        Language::C | Language::Cpp => {
            let adapter = native()?;
            let program = compile(file, language == Language::Cpp, say, cancel)?;
            Ok(Plan {
                launch: launch_arguments(adapter.kind, &program, &folder),
                adapter,
                cwd: folder,
            })
        }
        Language::Rythme if in_facile(file, top) => Err(Problem::Facile),
        Language::Python | Language::Rythme => {
            let adapter = if language == Language::Python {
                debugpy()?
            } else {
                rythme()?
            };
            let cwd = top.map(Path::to_path_buf).unwrap_or(folder);
            Ok(Plan {
                launch: launch_arguments(adapter.kind, file, &cwd),
                adapter,
                cwd,
            })
        }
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
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    // A group of its own: what the build starts (build scripts, the
    // compiler) stops with it.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|e| Problem::Other(e.to_string()))?;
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

/// Stops a program and every program it started.
fn kill_tree(child: &mut std::process::Child) {
    let pid = child.id().to_string();
    if cfg!(unix) {
        // It leads a process group of its own: the whole group goes.
        let _ = Command::new("kill")
            // The POSIX form: `kill -KILL -<pid>` of procps does nothing.
            .args(["-s", "KILL", "--", &format!("-{pid}")])
            .stderr(Stdio::null())
            .status();
    } else if cfg!(windows) {
        let mut command = Command::new("taskkill");
        command
            .args(["/T", "/F", "/PID", &pid])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let _ = command.status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Builds a Cargo project for debugging and gives its program.
fn cargo_build(
    root: &Path,
    file: &Path,
    say: &mut dyn FnMut(String),
    cancel: &AtomicBool,
) -> Result<PathBuf, Problem> {
    let cargo = which("cargo").ok_or(Problem::Missing {
        adapter: "cargo",
        install: "https://rustup.rs",
    })?;
    let mut command = Command::new(cargo);
    command
        .args(["build", "--message-format=json-render-diagnostics"])
        .current_dir(root);
    let lines = run_build(command, say, cancel)?;
    let messages: Vec<Value> = lines
        .iter()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    pick_executable(&messages, file).ok_or(Problem::NoProgram)
}

/// The program to debug among what Cargo built: the one whose source is
/// the file, else one of the package of the file, else the first.
pub fn pick_executable(messages: &[Value], file: &Path) -> Option<PathBuf> {
    let programs: Vec<(PathBuf, PathBuf, PathBuf)> = messages
        .iter()
        .filter(|m| m["reason"] == "compiler-artifact")
        .filter(|m| {
            m["target"]["kind"]
                .as_array()
                .is_some_and(|k| k.iter().any(|k| k == "bin"))
        })
        .filter_map(|m| {
            let exe = PathBuf::from(m["executable"].as_str()?);
            let src = PathBuf::from(m["target"]["src_path"].as_str().unwrap_or_default());
            let manifest = PathBuf::from(m["manifest_path"].as_str().unwrap_or_default());
            Some((exe, src, manifest.parent()?.to_path_buf()))
        })
        .collect();
    programs
        .iter()
        .find(|(_, src, _)| src == file)
        .or_else(|| programs.iter().find(|(_, _, dir)| file.starts_with(dir)))
        .or_else(|| programs.first())
        .map(|(exe, _, _)| exe.clone())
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
            } else {
                "sudo apt install build-essential"
            },
        })?;
    // A folder for each file: two files of the same name never meet.
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        file.hash(&mut h);
        h.finish()
    };
    let folder = std::env::temp_dir()
        .join("vyron-debug")
        .join(format!("{key:016x}"));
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
        command.current_dir(dir);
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
                &mut |_| {},
                &AtomicBool::new(false),
            );
            assert_eq!(plan.err(), Some(Problem::Facile), "{file}");
        }
        assert!(!in_facile(&dir.join("tool.ry"), Some(&dir)));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn what_launch_says() {
        let a = launch_arguments(Kind::Debugpy, Path::new("/p/a.py"), Path::new("/p"));
        assert_eq!(a["program"], "/p/a.py");
        assert_eq!(a["console"], "internalConsole");
        let b = launch_arguments(Kind::Lldb, Path::new("/p/a"), Path::new("/p"));
        assert_eq!(b["stopOnEntry"], false);
        assert_eq!(initialize_arguments(Kind::Gdb, "fr")["adapterID"], "gdb");
    }
}
