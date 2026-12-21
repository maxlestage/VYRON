//! Code Playground: a snippet run at once, in the language chosen, with
//! what it printed; the programs it needs found on the computer.

use regex::Regex;
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use vyron_core::Language;

/// A way to run a snippet: a program and its arguments, where `{file}` is
/// the snippet and `{bin}` the program it is compiled to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Way {
    /// The program.
    pub program: &'static str,
    /// Its arguments.
    pub args: &'static [&'static str],
    /// Whether it compiles `{bin}`, run afterwards.
    pub compiles: bool,
}

const fn run(program: &'static str, args: &'static [&'static str]) -> Way {
    Way {
        program,
        args,
        compiles: false,
    }
}

const fn compile(program: &'static str, args: &'static [&'static str]) -> Way {
    Way {
        program,
        args,
        compiles: true,
    }
}

/// A language of the playground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Runner {
    /// The language.
    pub language: Language,
    /// The name of the snippet's file.
    pub file: &'static str,
    /// The ways to run it, the preferred first.
    pub ways: &'static [Way],
    /// What a new snippet holds.
    pub example: &'static str,
}

/// The languages the playground runs.
pub const RUNNERS: &[Runner] = &[
    Runner {
        language: Language::Python,
        file: "main.py",
        ways: &[
            run("python3", &["{file}"]),
            run("python", &["{file}"]),
            run("py", &["{file}"]),
        ],
        example: "words = [\"rope\", \"caret\", \"cursor\"]\nfor w in sorted(words, key=len):\n    print(w, len(w))\n",
    },
    Runner {
        language: Language::JavaScript,
        file: "main.mjs",
        ways: &[
            run("node", &["{file}"]),
            run("bun", &["{file}"]),
            run("deno", &["run", "--quiet", "{file}"]),
        ],
        example: "const words = [\"rope\", \"caret\", \"cursor\"];\nfor (const w of words.toSorted((a, b) => a.length - b.length)) {\n  console.log(w, w.length);\n}\n",
    },
    Runner {
        language: Language::TypeScript,
        file: "main.ts",
        ways: &[
            run("bun", &["{file}"]),
            run("deno", &["run", "--quiet", "{file}"]),
            run(
                "node",
                &["--experimental-strip-types", "--no-warnings", "{file}"],
            ),
        ],
        example: "const words: string[] = [\"rope\", \"caret\", \"cursor\"];\nfor (const w of [...words].sort((a, b) => a.length - b.length)) {\n  console.log(w, w.length);\n}\n",
    },
    Runner {
        language: Language::Rust,
        file: "main.rs",
        ways: &[compile(
            "rustc",
            &["--edition", "2024", "-o", "{bin}", "{file}"],
        )],
        example: "fn main() {\n    let mut words = vec![\"rope\", \"caret\", \"cursor\"];\n    words.sort_by_key(|w| w.len());\n    for w in words {\n        println!(\"{w} {}\", w.len());\n    }\n}\n",
    },
    Runner {
        language: Language::Go,
        file: "main.go",
        ways: &[run("go", &["run", "{file}"])],
        example: "package main\n\nimport \"fmt\"\n\nfunc main() {\n\tfor _, w := range []string{\"rope\", \"caret\", \"cursor\"} {\n\t\tfmt.Println(w, len(w))\n\t}\n}\n",
    },
    Runner {
        language: Language::Ruby,
        file: "main.rb",
        ways: &[run("ruby", &["{file}"])],
        example: "%w[rope caret cursor].sort_by(&:length).each { |w| puts \"#{w} #{w.length}\" }\n",
    },
    Runner {
        language: Language::Php,
        file: "main.php",
        ways: &[run("php", &["{file}"])],
        example: "<?php\n$words = ['rope', 'caret', 'cursor'];\nforeach ($words as $w) {\n    echo $w, ' ', strlen($w), PHP_EOL;\n}\n",
    },
    Runner {
        language: Language::Shell,
        file: "main.sh",
        ways: &[run("bash", &["{file}"]), run("sh", &["{file}"])],
        example: "for w in rope caret cursor; do\n  echo \"$w ${#w}\"\ndone\n",
    },
    Runner {
        language: Language::C,
        file: "main.c",
        ways: &[
            compile("cc", &["-o", "{bin}", "{file}"]),
            compile("clang", &["-o", "{bin}", "{file}"]),
            compile("gcc", &["-o", "{bin}", "{file}"]),
        ],
        example: "#include <stdio.h>\n#include <string.h>\n\nint main(void) {\n    const char *words[] = {\"rope\", \"caret\", \"cursor\"};\n    for (int i = 0; i < 3; i++) {\n        printf(\"%s %zu\\n\", words[i], strlen(words[i]));\n    }\n    return 0;\n}\n",
    },
    Runner {
        language: Language::Cpp,
        file: "main.cpp",
        ways: &[
            compile("c++", &["-std=c++20", "-o", "{bin}", "{file}"]),
            compile("clang++", &["-std=c++20", "-o", "{bin}", "{file}"]),
            compile("g++", &["-std=c++20", "-o", "{bin}", "{file}"]),
        ],
        example: "#include <iostream>\n#include <string>\n#include <vector>\n\nint main() {\n    std::vector<std::string> words{\"rope\", \"caret\", \"cursor\"};\n    for (const auto &w : words) {\n        std::cout << w << ' ' << w.size() << '\\n';\n    }\n}\n",
    },
    Runner {
        language: Language::Java,
        file: "Main.java",
        ways: &[run("java", &["{file}"])],
        example: "public class Main {\n    public static void main(String[] args) {\n        for (String w : new String[] {\"rope\", \"caret\", \"cursor\"}) {\n            System.out.println(w + \" \" + w.length());\n        }\n    }\n}\n",
    },
    Runner {
        language: Language::CSharp,
        file: "main.cs",
        ways: &[run("dotnet", &["run", "{file}"])],
        example: "foreach (var w in new[] { \"rope\", \"caret\", \"cursor\" })\n{\n    System.Console.WriteLine($\"{w} {w.Length}\");\n}\n",
    },
    Runner {
        language: Language::Swift,
        file: "main.swift",
        ways: &[run("swift", &["{file}"])],
        example: "for w in [\"rope\", \"caret\", \"cursor\"] {\n    print(w, w.count)\n}\n",
    },
    Runner {
        language: Language::Dart,
        file: "main.dart",
        ways: &[run("dart", &["run", "{file}"])],
        example: "void main() {\n  for (final w in ['rope', 'caret', 'cursor']) {\n    print('$w ${w.length}');\n  }\n}\n",
    },
    Runner {
        language: Language::Rythme,
        file: "main.ry",
        ways: &[run("rythme", &["{file}"])],
        example: "print(\"rope\")\nprint(\"caret\")\nprint(\"cursor\")\n",
    },
];

/// The runner of a language.
pub fn runner(language: Language) -> Option<&'static Runner> {
    RUNNERS.iter().find(|r| r.language == language)
}

/// Where `program` is, from the folders of `PATH`.
pub fn find(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let suffixes: Vec<String> = if cfg!(windows) {
        let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".into());
        exts.split(';').map(|e| e.to_ascii_lowercase()).collect()
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path) {
        for s in &suffixes {
            let p = dir.join(format!("{program}{s}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// The first way of `runner` whose program is on the computer.
pub fn available(runner: &Runner) -> Option<(Way, PathBuf)> {
    runner
        .ways
        .iter()
        .find_map(|w| find(w.program).map(|p| (*w, p)))
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// The program ended, with this code when it gave one.
    Exited(Option<i32>),
    /// The compiler refused the snippet.
    NotCompiled,
    /// It ran longer than allowed, and was stopped.
    TimedOut,
    /// It was stopped on request.
    Stopped,
    /// It could not be started.
    NotStarted(String),
}

/// What a run gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// What it printed.
    pub stdout: String,
    /// What it printed as errors (the compiler's too).
    pub stderr: String,
    /// How it ended.
    pub ended: Ended,
    /// How long the program ran.
    pub took: Duration,
    /// How long it took to compile, for a compiled language.
    pub compiled_in: Option<Duration>,
}

impl Outcome {
    /// Whether it went well.
    pub fn ok(&self) -> bool {
        self.ended == Ended::Exited(Some(0))
    }
}

/// The most bytes of output kept, for each of the two.
const MOST_OUTPUT: usize = 1024 * 1024;

/// What a pipe gave so far.
type Kept = std::sync::Arc<std::sync::Mutex<Vec<u8>>>;

/// Reads a pipe into `kept` (at most [`MOST_OUTPUT`] bytes), then drains
/// it, on a thread of its own; an error when the system cannot start one.
fn drain(
    name: &str,
    mut pipe: impl Read + Send + 'static,
    kept: Kept,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut k) = kept.lock() {
                    let room = MOST_OUTPUT.saturating_sub(k.len());
                    k.extend_from_slice(&buf[..n.min(room)]);
                }
            }
        })
}

/// The text a pipe gave.
fn text_of(kept: &Kept) -> String {
    kept.lock()
        .map(|k| String::from_utf8_lossy(&k).into_owned())
        .unwrap_or_default()
}

/// Stops a program and every program it started.
pub(crate) fn kill_tree(child: &mut std::process::Child) {
    let pid = child.id().to_string();
    if cfg!(unix) {
        // It leads a process group of its own: the whole group goes.
        let _ = Command::new("kill")
            // The POSIX form: `kill -KILL -<pid>` of procps does nothing.
            .args(["-s", "KILL", "--", &format!("-{pid}")])
            .stderr(Stdio::null())
            .status();
    } else if cfg!(windows) {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &pid])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs a command until it ends, `limit` passes or `cancel` is set.
fn run_command(
    mut command: Command,
    stdin: &str,
    limit: Duration,
    cancel: &AtomicBool,
) -> (String, String, Ended, Duration) {
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let start = Instant::now();
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            return (
                String::new(),
                String::new(),
                Ended::NotStarted(e.to_string()),
                Duration::ZERO,
            );
        }
    };
    let (out, err) = (Kept::default(), Kept::default());
    let mut readers = Vec::new();
    // Written to and read on threads of their own: a computer that cannot
    // start one gets the program stopped and the reason, not a crash.
    let started = (|| {
        if let Some(mut pipe) = child.stdin.take() {
            let input = stdin.to_owned();
            std::thread::Builder::new()
                .name("vyron-playground-stdin".into())
                .spawn(move || {
                    let _ = pipe.write_all(input.as_bytes());
                })?;
        }
        if let Some(p) = child.stdout.take() {
            readers.push(drain("vyron-playground-stdout", p, out.clone())?);
        }
        if let Some(p) = child.stderr.take() {
            readers.push(drain("vyron-playground-stderr", p, err.clone())?);
        }
        std::io::Result::Ok(())
    })();
    if let Err(e) = started {
        kill_tree(&mut child);
        return (
            String::new(),
            String::new(),
            Ended::NotStarted(e.to_string()),
            start.elapsed(),
        );
    }
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ended::Exited(status.code()),
            Ok(None) => {}
            Err(e) => break Ended::NotStarted(e.to_string()),
        }
        if cancel.load(Ordering::Relaxed) {
            kill_tree(&mut child);
            break Ended::Stopped;
        }
        if start.elapsed() > limit {
            kill_tree(&mut child);
            break Ended::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let took = start.elapsed();
    // A program it started may still hold the pipes: not waited for long.
    let wait = Instant::now();
    while readers.iter().any(|r| !r.is_finished()) && wait.elapsed() < Duration::from_millis(300) {
        std::thread::sleep(Duration::from_millis(2));
    }
    (text_of(&out), text_of(&err), ended, took)
}

/// The arguments of a way, its placeholders filled.
fn args(way: &Way, file: &Path, bin: &Path) -> Vec<String> {
    way.args
        .iter()
        .map(|a| match *a {
            "{file}" => file.to_string_lossy().into_owned(),
            "{bin}" => bin.to_string_lossy().into_owned(),
            other => other.to_owned(),
        })
        .collect()
}

/// Runs `code` with `way` (its program at `program`) in the folder `dir`,
/// `stdin` given to it, for at most `limit`. Blocks. The folder is left
/// out of what is printed: `main.py`, not `/tmp/…/main.py`.
pub fn execute(
    runner: &Runner,
    found: (&Way, &Path),
    code: &str,
    stdin: &str,
    dir: &Path,
    limit: Duration,
    cancel: &AtomicBool,
) -> Outcome {
    let mut out = execute_in(runner, found, code, stdin, dir, limit, cancel);
    let mut prefixes = vec![format!("{}{}", dir.display(), std::path::MAIN_SEPARATOR)];
    if let Ok(real) = std::fs::canonicalize(dir) {
        prefixes.push(format!("{}{}", real.display(), std::path::MAIN_SEPARATOR));
    }
    for prefix in prefixes {
        out.stdout = out.stdout.replace(&prefix, "");
        out.stderr = out.stderr.replace(&prefix, "");
    }
    out
}

fn execute_in(
    runner: &Runner,
    (way, program): (&Way, &Path),
    code: &str,
    stdin: &str,
    dir: &Path,
    limit: Duration,
    cancel: &AtomicBool,
) -> Outcome {
    let not_started = |e: String| Outcome {
        stdout: String::new(),
        stderr: String::new(),
        ended: Ended::NotStarted(e),
        took: Duration::ZERO,
        compiled_in: None,
    };
    if let Err(e) = std::fs::create_dir_all(dir) {
        return not_started(e.to_string());
    }
    let file = dir.join(runner.file);
    if let Err(e) = std::fs::write(&file, code) {
        return not_started(e.to_string());
    }
    let bin = dir.join(format!("main{}", std::env::consts::EXE_SUFFIX));
    let mut command = Command::new(program);
    command.args(args(way, &file, &bin)).current_dir(dir);
    if !way.compiles {
        let (stdout, stderr, ended, took) = run_command(command, stdin, limit, cancel);
        return Outcome {
            stdout,
            stderr,
            ended,
            took,
            compiled_in: None,
        };
    }
    let _ = std::fs::remove_file(&bin);
    let (_, compiler, ended, compiled_in) = run_command(command, "", limit, cancel);
    match ended {
        Ended::Exited(Some(0)) => {}
        Ended::Exited(_) => {
            return Outcome {
                stdout: String::new(),
                stderr: compiler,
                ended: Ended::NotCompiled,
                took: Duration::ZERO,
                compiled_in: Some(compiled_in),
            };
        }
        other => {
            return Outcome {
                stdout: String::new(),
                stderr: compiler,
                ended: other,
                took: Duration::ZERO,
                compiled_in: Some(compiled_in),
            };
        }
    }
    let mut command = Command::new(&bin);
    command.current_dir(dir);
    let left = limit.saturating_sub(compiled_in);
    let (stdout, stderr, ended, took) = run_command(command, stdin, left, cancel);
    Outcome {
        stdout,
        // What the compiler warned about comes first.
        stderr: if compiler.trim().is_empty() {
            stderr
        } else {
            format!("{compiler}{stderr}")
        },
        ended,
        took,
        compiled_in: Some(compiled_in),
    }
}

/// The lines of the snippet (from 0) an error message points at: `main.rs:3:5`,
/// `File "main.py", line 3`, `main.go:3`…
pub fn error_lines(text: &str, file: &str) -> BTreeSet<usize> {
    let name = regex::escape(file);
    let Ok(re) = Regex::new(&format!(
        r#"{name}(?::(\d+)|",? line (\d+)|\((\d+)(?:,\d+)?\))"#
    )) else {
        return BTreeSet::new();
    };
    re.captures_iter(text)
        .filter_map(|c| {
            c.get(1)
                .or_else(|| c.get(2))
                .or_else(|| c.get(3))
                .and_then(|m| m.as_str().parse::<usize>().ok())
        })
        .filter(|&n| n > 0)
        .map(|n| n - 1)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("vyron-playground-{name}-{}", std::process::id()))
    }

    #[cfg(unix)]
    #[test]
    fn what_a_program_started_stops_with_it() {
        let late = std::env::temp_dir().join(format!("vyron-tree-late-{}", std::process::id()));
        let _ = std::fs::remove_file(&late);
        let mut command = Command::new("sh");
        command.arg("-c").arg(format!(
            "(sleep 1; echo late > '{}') & sleep 60",
            late.display()
        ));
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        kill_tree(&mut child);
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!late.exists(), "a program it started went on");
    }

    #[test]
    fn every_language_has_a_way_and_an_example() {
        for r in RUNNERS {
            assert!(!r.ways.is_empty(), "{:?}", r.language);
            assert!(!r.example.is_empty());
            assert!(r.ways.iter().all(|w| w.args.contains(&"{file}")));
            assert!(
                r.ways
                    .iter()
                    .all(|w| !w.compiles || w.args.contains(&"{bin}"))
            );
        }
        assert_eq!(runner(Language::Rust).unwrap().file, "main.rs");
        assert!(runner(Language::Markdown).is_none());
    }

    #[test]
    fn finds_lines_in_errors() {
        let rust = "error[E0425]: cannot find value `x`\n --> main.rs:3:13\n";
        assert_eq!(error_lines(rust, "main.rs"), BTreeSet::from([2]));
        let py =
            "Traceback (most recent call last):\n  File \"/tmp/x/main.py\", line 4, in <module>\n";
        assert_eq!(error_lines(py, "main.py"), BTreeSet::from([3]));
        let go = "./main.go:7:2: undefined: y\n";
        assert_eq!(error_lines(go, "main.go"), BTreeSet::from([6]));
        let js = "file:///tmp/main.mjs:2\n    throw new Error('x')\n";
        assert_eq!(error_lines(js, "main.mjs"), BTreeSet::from([1]));
        let cs = "main.cs(5,9): error CS1002: ; expected\n";
        assert_eq!(error_lines(cs, "main.cs"), BTreeSet::from([4]));
        assert!(error_lines("main.rs is fine", "main.rs").is_empty());
    }

    #[test]
    fn runs_a_shell_snippet_with_input_and_stops_a_long_one() {
        let Some(found) = available(runner(Language::Shell).unwrap()) else {
            return;
        };
        let r = runner(Language::Shell).unwrap();
        let dir = temp("shell");
        let cancel = AtomicBool::new(false);
        let out = execute(
            r,
            (&found.0, &found.1),
            "read name\necho \"hello $name\"\necho oops >&2\nexit 3\n",
            "Ada\n",
            &dir,
            Duration::from_secs(10),
            &cancel,
        );
        assert_eq!(out.stdout, "hello Ada\n");
        assert_eq!(out.stderr, "oops\n");
        assert_eq!(out.ended, Ended::Exited(Some(3)));
        assert!(!out.ok());
        let out = execute(
            r,
            (&found.0, &found.1),
            "echo started\nsleep 5\n",
            "",
            &dir,
            Duration::from_millis(300),
            &cancel,
        );
        assert_eq!(out.ended, Ended::TimedOut);
        assert_eq!(out.stdout, "started\n");
        assert!(out.took < Duration::from_secs(3));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn leaves_the_folder_out_of_errors() {
        let r = runner(Language::Python).unwrap();
        let Some(found) = available(r) else {
            return;
        };
        let dir = temp("python");
        let cancel = AtomicBool::new(false);
        let out = execute(
            r,
            (&found.0, &found.1),
            "print('hi')\nx = y\n",
            "",
            &dir,
            Duration::from_secs(20),
            &cancel,
        );
        assert_eq!(out.stdout, "hi\n");
        assert!(
            out.stderr.contains("File \"main.py\", line 2"),
            "{}",
            out.stderr
        );
        assert_eq!(error_lines(&out.stderr, r.file), BTreeSet::from([1]));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn compiles_then_runs_rust() {
        let r = runner(Language::Rust).unwrap();
        let Some(found) = available(r) else {
            return;
        };
        let dir = temp("rust");
        let cancel = AtomicBool::new(false);
        let out = execute(
            r,
            (&found.0, &found.1),
            r.example,
            "",
            &dir,
            Duration::from_secs(60),
            &cancel,
        );
        assert!(out.ok(), "{out:?}");
        assert_eq!(out.stdout, "rope 4\ncaret 5\ncursor 6\n");
        assert!(out.compiled_in.is_some());
        let out = execute(
            r,
            (&found.0, &found.1),
            "fn main() {\n    let a = 1;\n    let b: String = a;\n}\n",
            "",
            &dir,
            Duration::from_secs(60),
            &cancel,
        );
        assert_eq!(out.ended, Ended::NotCompiled);
        assert!(
            error_lines(&out.stderr, r.file).contains(&2),
            "{}",
            out.stderr
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
