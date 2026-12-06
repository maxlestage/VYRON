//! Which debugger goes with which language, how to start it, and how to
//! get the program it debugs: built with Cargo for Rust, compiled with the
//! C compiler for a C or C++ file, as it is for Python.

use crate::{Value, json};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use vyron_core::Language;
use vyron_lsp::servers::which;

/// The debuggers VYRON knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `lldb-dap` (once `lldb-vscode`), of LLVM: Rust, C, C++, Swift.
    Lldb,
    /// GDB, which speaks the protocol itself since its version 14.
    Gdb,
    /// debugpy, for Python.
    Debugpy,
}

impl Kind {
    /// Its name, for the person.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Lldb => "lldb-dap",
            Kind::Gdb => "GDB",
            Kind::Debugpy => "debugpy",
        }
    }

    /// Whether `launch` waits for the breakpoints: GDB starts the program
    /// as soon as it is asked, so it is asked once they are set (after
    /// `configurationDone`); the others are asked at once, and set the
    /// breakpoints when they say they are ready (`initialized`).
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
    /// The program could not be built: the end of what the build said.
    Build(String),
    /// The build made no program to run (a library).
    NoProgram,
    /// Something else went wrong, in a sentence.
    Other(String),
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
        Kind::Lldb => json!({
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
/// thread of its own.
pub fn prepare(
    file: &Path,
    language: Language,
    top: Option<&Path>,
    say: &mut dyn FnMut(String),
) -> Result<Plan, Problem> {
    let folder = file.parent().unwrap_or(file).to_path_buf();
    match language {
        Language::Rust => {
            let adapter = native()?;
            let root = root_with(file, "Cargo.toml", top).unwrap_or(folder);
            let program = cargo_build(&root, file, say)?;
            let cwd = top.map(Path::to_path_buf).unwrap_or(root);
            Ok(Plan {
                launch: launch_arguments(adapter.kind, &program, &cwd),
                adapter,
                cwd,
            })
        }
        Language::C | Language::Cpp => {
            let adapter = native()?;
            let program = compile(file, language == Language::Cpp, say)?;
            Ok(Plan {
                launch: launch_arguments(adapter.kind, &program, &folder),
                adapter,
                cwd: folder,
            })
        }
        Language::Python => {
            let adapter = debugpy()?;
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
/// standard output, as lines.
fn run_build(mut command: Command, say: &mut dyn FnMut(String)) -> Result<Vec<String>, Problem> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| Problem::Other(e.to_string()))?;
    let stdout = child.stdout.take().expect("piped");
    let stderr = child.stderr.take().expect("piped");
    let (sender, lines) = std::sync::mpsc::channel();
    let errors = std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let _ = sender.send(line);
        }
    });
    let mut out = Vec::new();
    let mut tail: Vec<String> = Vec::new();
    let mut tell = |line: String, tail: &mut Vec<String>| {
        tail.push(line.clone());
        if tail.len() > 30 {
            tail.remove(0);
        }
        say(line);
    };
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        out.push(line);
        for e in lines.try_iter() {
            tell(e, &mut tail);
        }
    }
    let _ = errors.join();
    for e in lines.try_iter() {
        tell(e, &mut tail);
    }
    let status = child.wait().map_err(|e| Problem::Other(e.to_string()))?;
    if !status.success() {
        return Err(Problem::Build(tail.join("\n")));
    }
    Ok(out)
}

/// Builds a Cargo project for debugging and gives its program.
fn cargo_build(root: &Path, file: &Path, say: &mut dyn FnMut(String)) -> Result<PathBuf, Problem> {
    let cargo = which("cargo").ok_or(Problem::Missing {
        adapter: "cargo",
        install: "https://rustup.rs",
    })?;
    let mut command = Command::new(cargo);
    command
        .args(["build", "--message-format=json-render-diagnostics"])
        .current_dir(root);
    let lines = run_build(command, say)?;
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
fn compile(file: &Path, cpp: bool, say: &mut dyn FnMut(String)) -> Result<PathBuf, Problem> {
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
    run_build(command, say)?;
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
    fn what_launch_says() {
        let a = launch_arguments(Kind::Debugpy, Path::new("/p/a.py"), Path::new("/p"));
        assert_eq!(a["program"], "/p/a.py");
        assert_eq!(a["console"], "internalConsole");
        let b = launch_arguments(Kind::Lldb, Path::new("/p/a"), Path::new("/p"));
        assert_eq!(b["stopOnEntry"], false);
        assert_eq!(initialize_arguments(Kind::Gdb, "fr")["adapterID"], "gdb");
    }
}
