//! Sessions with the real debuggers of the machine. Ignored by default:
//! `cargo test -p vyron-dap --test real -- --ignored`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::Language;
use vyron_dap::adapters::{self, Kind};
use vyron_dap::faults::{self, Cause, Fault};
use vyron_dap::{Incoming, Session, Value, json};

/// Waits for an event, or the answer to a request, keeping the rest.
fn wait_for(
    session: &mut Session,
    seen: &mut Vec<Incoming>,
    mut wanted: impl FnMut(&Incoming) -> bool,
) -> Incoming {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        if let Some(i) = seen.iter().position(&mut wanted) {
            return seen.remove(i);
        }
        if let Some(m) = session.wait(Duration::from_millis(200)) {
            if let Incoming::Closed(why) = &m {
                panic!("the debugger stopped: {why}");
            }
            if let Incoming::TimedOut { command, .. } = &m {
                panic!("no answer to {command}");
            }
            seen.push(m);
        }
    }
    panic!("nothing came; seen: {seen:#?}");
}

fn answer(session: &mut Session, seen: &mut Vec<Incoming>, seq: i64) -> Value {
    match wait_for(
        session,
        seen,
        |m| matches!(m, Incoming::Response { request_seq, .. } if *request_seq == seq),
    ) {
        Incoming::Response {
            result, command, ..
        } => result.unwrap_or_else(|e| panic!("{command} failed: {e}")),
        _ => unreachable!(),
    }
}

fn event(session: &mut Session, seen: &mut Vec<Incoming>, name: &str) -> Value {
    match wait_for(
        session,
        seen,
        |m| matches!(m, Incoming::Event { event, .. } if event == name),
    ) {
        Incoming::Event { body, .. } => body,
        _ => unreachable!(),
    }
}

/// The end of the configuration, and `launch` when it was not asked yet,
/// in the order of VYRON (see `Kind::configures_first`), for a debugger that
/// can do `able`. Gives the number of `launch`; the answers are all there
/// but that one.
fn configured(
    session: &mut Session,
    seen: &mut Vec<Incoming>,
    kind: Kind,
    able: &Value,
    launch: &Value,
    launched: Option<i64>,
) -> i64 {
    if !kind.configures_first(able) {
        let launched = launched.unwrap_or_else(|| session.request("launch", launch.clone()));
        let done = session.request("configurationDone", json!({}));
        answer(session, seen, done);
        return launched;
    }
    let done = session.request("configurationDone", json!({}));
    let heard = wait_for(
        session,
        seen,
        |m| matches!(m, Incoming::Response { request_seq, .. } if *request_seq == done),
    );
    let launched = session.request("launch", launch.clone());
    if let Incoming::Response { result: Err(_), .. } = heard {
        let done = session.request("configurationDone", json!({}));
        answer(session, seen, done);
    }
    launched
}

#[test]
#[ignore = "needs a C compiler and lldb-dap or gdb"]
fn a_c_program_stops_at_a_breakpoint_and_shows_its_variables() {
    debug_c(None, "first");
}

#[test]
#[ignore = "needs a C compiler and gdb 14 or later"]
fn gdb_does_the_same() {
    let Some(gdb) = gdb() else {
        return;
    };
    debug_c(Some(gdb), "gdb");
}

/// GDB, when it is here: VYRON takes lldb-dap first.
fn gdb() -> Option<adapters::Adapter> {
    let Some(program) = vyron_core::process::which("gdb") else {
        eprintln!("no gdb here");
        return None;
    };
    Some(adapters::Adapter {
        kind: Kind::Gdb,
        program,
        args: vec!["--interpreter=dap".into(), "-q".into()],
    })
}

/// Debugs a small C program, with a given debugger or the first found.
fn debug_c(adapter: Option<adapters::Adapter>, name: &str) {
    let dir = std::env::temp_dir().join(format!("vyron-dap-real-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("count.c");
    std::fs::write(
        &file,
        "#include <stdio.h>\n\nint main(void) {\n    int total = 0;\n    for (int i = 1; i <= 4; i++) {\n        total += i;\n    }\n    printf(\"%d\\n\", total);\n    return 0;\n}\n",
    )
    .unwrap();
    let mut said = Vec::new();
    let mut plan = adapters::prepare(
        &file,
        Language::C,
        Some(&dir),
        &[],
        &mut |l| said.push(l),
        &Default::default(),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    if let Some(adapter) = adapter {
        let program = plan.launch["program"].as_str().unwrap().to_owned();
        plan.launch = adapters::launch_arguments(adapter.kind, Path::new(&program), &[], &plan.cwd);
        plan.adapter = adapter;
    }
    stops_and_shows_total(plan, &file, 8);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs Rythme"]
fn a_rythme_program_stops_at_a_breakpoint_and_shows_its_variables() {
    let dir = std::env::temp_dir().join(format!("vyron-dap-real-rythme-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("count.ry");
    std::fs::write(
        &file,
        "fn count(xs)\n  total = sum(xs)\n  print(total)\nend\n\ncount([1 2 3 4])\n",
    )
    .unwrap();
    let plan = adapters::prepare(
        &file,
        Language::Rythme,
        Some(&dir),
        &[],
        &mut |_| {},
        &Default::default(),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    stops_and_shows_total(plan, &file, 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Debugs `file` until its breakpoint, where `total` is 10, then to its end.
fn stops_and_shows_total(plan: adapters::Plan, file: &Path, line: usize) {
    eprintln!("debugger: {:?}", plan.adapter);
    let mut session = Session::start_for(&plan, || {}).unwrap();
    let mut seen = Vec::new();

    let init = session.request(
        "initialize",
        adapters::initialize_arguments(plan.adapter.kind, "en"),
    );
    let able = answer(&mut session, &mut seen, init);
    let kind = plan.adapter.kind;
    let launch = (!kind.launches_last()).then(|| session.request("launch", plan.launch.clone()));
    event(&mut session, &mut seen, "initialized");
    let set = session.request(
        "setBreakpoints",
        json!({
            "source": { "path": file },
            "breakpoints": [{ "line": line }],
        }),
    );
    let set = answer(&mut session, &mut seen, set);
    assert_eq!(
        set["breakpoints"].as_array().map(Vec::len),
        Some(1),
        "{set}"
    );
    let launch = configured(&mut session, &mut seen, kind, &able, &plan.launch, launch);
    answer(&mut session, &mut seen, launch);

    let stopped = event(&mut session, &mut seen, "stopped");
    let thread = stopped["threadId"].as_i64().unwrap_or(1);
    let trace = session.request("stackTrace", json!({ "threadId": thread, "levels": 20 }));
    let trace = answer(&mut session, &mut seen, trace);
    let top = &trace["stackFrames"][0];
    assert_eq!(top["line"], line, "{trace}");
    assert!(
        top["source"]["path"]
            .as_str()
            .unwrap_or_default()
            .ends_with(file.file_name().unwrap().to_str().unwrap())
    );
    let scopes = session.request("scopes", json!({ "frameId": top["id"] }));
    let scopes = answer(&mut session, &mut seen, scopes);
    let locals = scopes["scopes"][0]["variablesReference"].clone();
    let vars = session.request("variables", json!({ "variablesReference": locals }));
    let vars = answer(&mut session, &mut seen, vars);
    let total = vars["variables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == "total")
        .unwrap_or_else(|| panic!("{vars}"));
    assert_eq!(total["value"], "10");
    let eval = session.request(
        "evaluate",
        json!({ "expression": "total * 2", "frameId": top["id"], "context": kind.console_context() }),
    );
    let eval = answer(&mut session, &mut seen, eval);
    assert!(
        eval["result"].as_str().unwrap_or_default().contains("20"),
        "{eval}"
    );

    let go = session.request("continue", json!({ "threadId": thread }));
    answer(&mut session, &mut seen, go);
    let exited = event(&mut session, &mut seen, "exited");
    assert_eq!(exited["exitCode"], 0);
}

/// The tests of a language, up to a breakpoint in one of them. `total` is 10
/// there, and the function of the test is over it in the stack.
fn debug_tests(name: &str, files: &[(&str, &str)], file: &str, line: usize) -> adapters::Plan {
    let dir = std::env::temp_dir().join(format!("vyron-dap-tests-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (file, text) in files {
        let file = dir.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let dir = std::fs::canonicalize(&dir).unwrap();
    let file = dir.join(file);
    let plan = adapters::prepare(
        &file,
        Language::from_path(&file),
        Some(&dir),
        &[],
        &mut |l| eprintln!("{l}"),
        &Default::default(),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    stops_and_shows_total(plan.clone(), &file, line);
    let _ = std::fs::remove_dir_all(&dir);
    plan
}

const RUST_SHOP: (&str, &str) = (
    "Cargo.toml",
    "[package]\nname = \"shop\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
);

/// A program is there too: the file of tests is not it.
#[test]
#[ignore = "needs lldb-dap or gdb"]
fn the_tests_of_a_rust_file_are_debugged() {
    let test = "#[test]\nfn four_items() {\n    let total: i32 = (1..=4).sum();\n    \
                let seen = total;\n    assert_eq!(seen, 10);\n}\n";
    let files = [
        RUST_SHOP,
        ("src/main.rs", "fn main() {\n    println!(\"no\");\n}\n"),
        ("tests/cart.rs", test),
    ];
    debug_tests("rust-file", &files, "tests/cart.rs", 4);
}

#[test]
#[ignore = "needs lldb-dap or gdb"]
fn the_tests_of_a_rust_library_are_debugged() {
    let cart = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn four_items() {\n        \
                let total: i32 = (1..=4).sum();\n        let seen = total;\n        assert_eq!(seen, 10);\n    }\n}\n";
    let files = [
        RUST_SHOP,
        (
            "src/lib.rs",
            "mod cart;\n\n#[test]\nfn another() {\n    panic!(\"not of the file\");\n}\n",
        ),
        ("src/cart.rs", cart),
    ];
    let plan = debug_tests("rust-library", &files, "src/cart.rs", 6);
    assert_eq!(plan.launch["args"][2], "cart::", "{:?}", plan.launch);
}

#[test]
#[ignore = "needs Python with debugpy and pytest"]
fn the_tests_of_a_python_file_are_debugged_with_pytest() {
    let test = "from cart import count\n\ndef test_four_items():\n    total = count([1, 2, 3, 4])\n    \
                assert total == 10\n";
    let files = [
        ("pytest.ini", "[pytest]\npythonpath = src\n"),
        ("src/cart.py", "def count(items):\n    return sum(items)\n"),
        ("tests/test_cart.py", test),
    ];
    let plan = debug_tests("pytest", &files, "tests/test_cart.py", 5);
    assert_eq!(plan.launch["module"], "pytest");
}

#[test]
#[ignore = "needs Python with debugpy"]
fn the_tests_of_a_python_file_are_debugged_without_pytest() {
    let test = "import unittest\n\nclass Cart(unittest.TestCase):\n    def test_four_items(self):\n        \
                total = sum([1, 2, 3, 4])\n        self.assertEqual(total, 10)\n";
    let files = [("tests/test_cart.py", test)];
    let plan = debug_tests("unittest", &files, "tests/test_cart.py", 6);
    assert_eq!(plan.launch["module"], "unittest");
}

/// A project in a folder of the one open: its tests import from there.
#[test]
#[ignore = "needs Python with debugpy"]
fn the_tests_of_a_python_subproject_are_debugged_from_its_folder() {
    let test = "import unittest\nfrom shop.cart import count\n\nclass Cart(unittest.TestCase):\n    \
                def test_four_items(self):\n        total = count([1, 2, 3, 4])\n        \
                self.assertEqual(total, 10)\n";
    let files = [
        ("stock/pyproject.toml", "[project]\nname = \"stock\"\n"),
        ("stock/shop/__init__.py", ""),
        (
            "stock/shop/cart.py",
            "def count(items):\n    return sum(items)\n",
        ),
        ("stock/tests/test_cart.py", test),
    ];
    let plan = debug_tests("subproject", &files, "stock/tests/test_cart.py", 7);
    assert!(plan.cwd.ends_with("stock"), "{:?}", plan.cwd);
}

/// The arguments given to the programs that stop on an error: a space,
/// quotes, a backslash at the end, nothing, and what a shell would replace.
const TYPED: &str = r#""Nora Petit" 'say "hi"' C:\shop\ "" $HOME *"#;

/// What a program that writes each of them on a line writes.
const GIVEN: [&str; 6] = [
    "[Nora Petit]",
    "[say \"hi\"]",
    r"[C:\shop\]",
    "[]",
    "[$HOME]",
    "[*]",
];

/// A folder with one program in it, its file and its folder.
fn program(name: &str, file: &str, text: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("vyron-dap-error-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    let file = dir.join(file);
    std::fs::write(&file, text).unwrap();
    (dir, file)
}

/// Gets a program ready with the arguments of `TYPED`.
fn ready(dir: &Path, file: &Path, adapter: Option<adapters::Adapter>) -> adapters::Plan {
    let args = vyron_dap::arguments::split(TYPED).unwrap();
    let mut plan = adapters::prepare(
        file,
        Language::from_path(file),
        Some(dir),
        &args,
        &mut |l| eprintln!("{l}"),
        &Default::default(),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    if let Some(adapter) = adapter {
        let program = plan.launch["program"].as_str().unwrap().to_owned();
        plan.launch =
            adapters::launch_arguments(adapter.kind, Path::new(&program), &args, &plan.cwd);
        plan.adapter = adapter;
    }
    plan
}

/// A session where VYRON asks to stop at the errors, as it does in its
/// window, up to the end of the configuration.
struct Errors {
    session: Session,
    /// What was built for it stays as long as it.
    _plan: adapters::Plan,
    seen: Vec<Incoming>,
    kind: Kind,
    /// What the program and the debugger wrote.
    wrote: String,
}

impl Errors {
    fn start(plan: adapters::Plan, language: Language, every: bool) -> Errors {
        eprintln!("debugger: {:?}", plan.adapter);
        let kind = plan.adapter.kind;
        let mut session = Session::start_for(&plan, || {}).unwrap();
        let mut seen = Vec::new();
        let init = session.request("initialize", adapters::initialize_arguments(kind, "en"));
        let able = answer(&mut session, &mut seen, init);
        let launch =
            (!kind.launches_last()).then(|| session.request("launch", plan.launch.clone()));
        event(&mut session, &mut seen, "initialized");
        let functions: Vec<Value> = faults::functions(language)
            .iter()
            .map(|f| json!({ "name": f }))
            .collect();
        if !functions.is_empty() {
            session.request(
                "setFunctionBreakpoints",
                json!({ "breakpoints": functions }),
            );
        }
        if let Some(asked) = faults::exception_breakpoints(&able, every) {
            session.request("setExceptionBreakpoints", asked);
        }
        configured(&mut session, &mut seen, kind, &able, &plan.launch, launch);
        Errors {
            session,
            _plan: plan,
            seen,
            kind,
            wrote: String::new(),
        }
    }

    /// The error of the next stop, and the line of `file` it is told at.
    fn next(&mut self, file: &Path) -> (Fault, i64) {
        let Errors { session, seen, .. } = self;
        let stopped = event(session, seen, "stopped");
        let thread = stopped["threadId"].as_i64().unwrap_or(1);
        let trace = session.request("stackTrace", json!({ "threadId": thread, "levels": 64 }));
        let trace = answer(session, seen, trace);
        let frames = trace["stackFrames"].as_array().unwrap();
        let mut fault = faults::of_stop(self.kind, &stopped)
            .or_else(|| faults::of_function(frames[0]["name"].as_str()?))
            .unwrap_or_else(|| panic!("not an error: {stopped} {trace}"));
        if self.kind == Kind::Gdb && fault.cause == Cause::Other {
            let number = session.request(
                "evaluate",
                json!({ "expression": faults::SIGNAL_NUMBER, "frameId": frames[0]["id"],
                    "context": self.kind.console_context() }),
            );
            let number = answer(session, seen, number);
            fault = faults::of_signal(number["result"].as_str().unwrap()).unwrap();
        }
        let mut question = faults::question(self.kind, &stopped);
        while let Some(asked) = question {
            let about = session.request(
                "evaluate",
                json!({ "expression": asked, "frameId": frames[0]["id"],
                    "context": self.kind.console_context() }),
            );
            let about = wait_for(
                session,
                seen,
                |m| matches!(m, Incoming::Response { request_seq, .. } if *request_seq == about),
            );
            let about = match &about {
                Incoming::Response { result: Ok(b), .. } => b["result"].as_str(),
                _ => None,
            };
            question = None;
            match faults::next_question(asked, about) {
                faults::Learnt::Ask(next) => question = Some(next),
                faults::Learnt::Known(known) => fault = known,
                faults::Learnt::Nothing => {}
            }
        }
        let line = frames
            .iter()
            .find(|f| {
                f["source"]["path"]
                    .as_str()
                    .is_some_and(|p| Path::new(p) == file)
            })
            .unwrap_or_else(|| panic!("no line of {}: {trace}", file.display()))["line"]
            .as_i64()
            .unwrap();
        // What was written may come after the stop.
        let wait = Instant::now() + Duration::from_millis(500);
        while let Some(left) = wait.checked_duration_since(Instant::now()) {
            seen.extend(session.wait(left));
        }
        self.read();
        (fault, line)
    }

    /// Takes what was written out of what came.
    fn read(&mut self) {
        self.seen.retain(|m| match m {
            Incoming::Event { event, body } if event == "output" => {
                // debugpy tells its version there, not the person.
                if body["category"] != "telemetry" {
                    self.wrote += body["output"].as_str().unwrap_or_default();
                }
                false
            }
            _ => true,
        });
    }

    /// The program was given the arguments as they were typed.
    fn was_given_all(&self) {
        let lines: Vec<&str> = self.wrote.lines().map(str::trim_end).collect();
        for given in GIVEN {
            assert!(lines.contains(&given), "{given} not in {:?}", self.wrote);
        }
    }

    fn goes_on(&mut self) {
        self.session.request("continue", json!({ "threadId": 1 }));
    }
}

const PYTHON: &str = "import sys\n\n\ndef price(text):\n    return int(text)\n\n\nfor given in sys.argv[1:]:\n    print(f\"[{given}]\")\nprint(\"prefix\", sys.prefix)\ntry:\n    price(\"none\")\nexcept ValueError:\n    print(\"caught\")\nprice(sys.argv[1])\n";

#[test]
#[ignore = "needs Python with debugpy"]
fn a_python_program_stops_on_the_error_nothing_catches() {
    let (dir, file) = program("python", "price.py", PYTHON);
    let mut run = Errors::start(ready(&dir, &file, None), Language::Python, false);
    let (fault, line) = run.next(&file);
    assert_eq!(
        fault.said,
        "ValueError: invalid literal for int() with base 10: 'Nora Petit'"
    );
    assert_eq!(line, 5);
    assert!(run.wrote.contains("caught"), "{}", run.wrote);
    run.was_given_all();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs Python with debugpy"]
fn a_python_program_stops_on_each_error_when_asked() {
    let (dir, file) = program("python-each", "price.py", PYTHON);
    let mut run = Errors::start(ready(&dir, &file, None), Language::Python, true);
    let (fault, line) = run.next(&file);
    assert_eq!(
        fault.said,
        "ValueError: invalid literal for int() with base 10: 'none'"
    );
    assert_eq!(line, 5);
    assert!(!run.wrote.contains("caught"), "{}", run.wrote);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The error of a program it started names a signal: it is told as it is.
#[test]
#[ignore = "needs Python with debugpy, on Linux or macOS"]
fn a_python_error_that_names_a_signal_is_told_as_it_is() {
    let (dir, file) = program(
        "python-signal",
        "shop.py",
        "import subprocess\n\nsubprocess.run([\"sh\", \"-c\", \"kill -SEGV $$\"], check=True)\n",
    );
    let mut run = Errors::start(ready(&dir, &file, None), Language::Python, false);
    let (fault, line) = run.next(&file);
    assert_eq!((fault.cause, line), (Cause::Other, 3), "{fault:?}");
    assert!(
        fault.said.starts_with("CalledProcessError: Command") && fault.said.contains("SIGSEGV"),
        "{fault:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The files of the project are not the modules of Python: the debugger
/// took them for those, and did not start.
#[test]
#[ignore = "needs Python with debugpy"]
fn a_project_with_a_file_named_as_a_module_of_python_is_debugged() {
    let (dir, file) = program(
        "python-names",
        "price.py",
        "print(\"started\")\nint(\"none\")\n",
    );
    std::fs::write(dir.join("random.py"), "price = 3\n").unwrap();
    std::fs::write(dir.join("sysconfig.py"), "raise SystemExit(9)\n").unwrap();
    let mut run = Errors::start(ready(&dir, &file, None), Language::Python, false);
    let (fault, line) = run.next(&file);
    assert!(fault.said.starts_with("ValueError"), "{fault:?}");
    assert_eq!(line, 2);
    assert!(run.wrote.contains("started"), "{}", run.wrote);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The environment of the project runs the program, even without debugpy
/// in it: that of the computer is used.
#[test]
#[ignore = "needs Python with debugpy"]
fn a_python_program_runs_in_the_environment_of_its_project() {
    let (dir, file) = program("python-environment", "price.py", PYTHON);
    let python = vyron_core::python::of_computer().unwrap();
    let made = std::process::Command::new(python)
        .args(["-m", "venv", "--without-pip", ".venv"])
        .current_dir(&dir)
        .status()
        .unwrap();
    assert!(made.success());
    let mut run = Errors::start(ready(&dir, &file, None), Language::Python, false);
    run.next(&file);
    let own = format!("prefix {}", dir.join(".venv").display());
    assert!(run.wrote.contains(&own), "{own} not in {}", run.wrote);
    let _ = std::fs::remove_dir_all(&dir);
}

/// debugpy holds each Python the program starts, until it is debugged too:
/// the program waited for ever.
#[test]
#[ignore = "needs Python with debugpy"]
fn a_python_program_that_starts_another_ends() {
    let (dir, file) = program(
        "python-other",
        "two.py",
        "import subprocess\nimport sys\n\nsubprocess.run([sys.executable, \"-c\", \"pass\"], check=True)\nprint(\"both ended\")\n",
    );
    let mut run = Errors::start(ready(&dir, &file, None), Language::Python, false);
    let exited = event(&mut run.session, &mut run.seen, "exited");
    assert_eq!(exited["exitCode"], 0);
    run.read();
    assert!(run.wrote.contains("both ended"), "{}", run.wrote);
    let _ = std::fs::remove_dir_all(&dir);
}

const CPP: &str = "#include <iostream>\n#include <stdexcept>\n#include <vector>\n\nint price(const std::vector<int>& shelf, int at) {\n    return shelf.at(at);\n}\n\nint main(int count, char** given) {\n    for (int i = 1; i < count; i++) std::cout << \"[\" << given[i] << \"]\" << std::endl;\n    try {\n        throw std::runtime_error(\"none\");\n    } catch (const std::exception&) {\n        std::cout << \"caught\" << std::endl;\n    }\n    return price({1, 2}, 9);\n}\n";

/// Stops at the exception nothing catches, then, asked again, at each.
fn debug_cpp(adapter: Option<adapters::Adapter>, name: &str) {
    let (dir, file) = program(name, "price.cpp", CPP);
    let mut run = Errors::start(ready(&dir, &file, adapter.clone()), Language::Cpp, false);
    let (fault, line) = run.next(&file);
    assert_eq!((fault.cause, line), (Cause::Abort, 6), "{fault:?}");
    let written = faults::written(run.wrote.lines()).unwrap();
    assert!(written.contains("out_of_range"), "{written}");
    assert!(run.wrote.contains("caught"), "{}", run.wrote);
    run.was_given_all();
    drop(run);

    let mut run = Errors::start(ready(&dir, &file, adapter), Language::Cpp, true);
    let (fault, line) = run.next(&file);
    assert_eq!((fault.cause, line), (Cause::Thrown, 12), "{fault:?}");
    assert!(!run.wrote.contains("caught"), "{}", run.wrote);
    run.goes_on();
    let (fault, line) = run.next(&file);
    assert_eq!((fault.cause, line), (Cause::Thrown, 6), "{fault:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs a C++ compiler and lldb-dap or gdb"]
fn a_cpp_program_stops_on_its_exceptions() {
    debug_cpp(None, "cpp");
}

#[test]
#[ignore = "needs a C++ compiler and gdb 14 or later"]
fn a_cpp_program_stops_on_its_exceptions_with_gdb() {
    if let Some(gdb) = gdb() {
        debug_cpp(Some(gdb), "cpp-gdb");
    }
}

/// A program that runs on: GDB answers all that is asked before it stops,
/// and once it is paused, hears which errors to stop at.
#[test]
#[ignore = "needs a C++ compiler and gdb 14 or later"]
fn gdb_is_told_things_while_the_program_runs() {
    let Some(gdb) = gdb() else {
        return;
    };
    let text = "#include <chrono>\n#include <stdexcept>\n#include <thread>\n\nint main() {\n    for (int i = 0; i < 600; i++) {\n        try {\n            throw std::runtime_error(\"none\");\n        } catch (const std::exception&) {\n        }\n        std::this_thread::sleep_for(std::chrono::milliseconds(50));\n    }\n}\n";
    // The answer that got lost was only lost now and then.
    for i in 0..5 {
        let (dir, file) = program(&format!("cpp-gdb-runs-{i}"), "runs.cpp", text);
        let plan = ready(&dir, &file, Some(gdb.clone()));
        let mut run = Errors::start(plan, Language::Cpp, false);
        let Errors { session, seen, .. } = &mut run;
        let thread = event(session, seen, "thread")["threadId"].clone();
        std::thread::sleep(Duration::from_millis(200));
        let pause = session.request("pause", json!({ "threadId": thread }));
        answer(session, seen, pause);
        let stopped = event(session, seen, "stopped");
        assert_eq!(faults::reason(Kind::Gdb, &stopped), "pause");
        let every = session.request("setExceptionBreakpoints", json!({ "filters": ["throw"] }));
        answer(session, seen, every);
        let go = session.request("continue", json!({ "threadId": thread }));
        answer(session, seen, go);
        let (fault, line) = run.next(&file);
        assert_eq!((fault.cause, line), (Cause::Thrown, 8), "{fault:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Two crashes of C: forbidden memory, a division by zero.
fn debug_crash(adapter: Option<adapters::Adapter>, name: &str) {
    let text = "#include <stdio.h>\n\nint main(int count, char** given) {\n    int* none = NULL;\n    if (count == 7) return *none;\n    return count / (count - 1);\n}\n";
    let (dir, file) = program(name, "crash.c", text);
    let mut plan = ready(&dir, &file, adapter);
    let mut run = Errors::start(plan.clone(), Language::C, false);
    let (fault, line) = run.next(&file);
    assert_eq!((fault.cause, line), (Cause::Memory, 5), "{fault:?}");
    assert_eq!(fault.said, "SIGSEGV");
    // On an Arm, a division by zero gives zero.
    if cfg!(target_arch = "x86_64") {
        plan.launch["args"] = json!([]);
        let (fault, line) = Errors::start(plan, Language::C, false).next(&file);
        assert_eq!((fault.cause, line), (Cause::Arithmetic, 6), "{fault:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs a C compiler and lldb-dap or gdb, on Linux"]
fn a_c_program_stops_where_it_crashes() {
    debug_crash(None, "c");
}

#[test]
#[ignore = "needs a C compiler and gdb 14 or later, on Linux"]
fn a_c_program_stops_where_it_crashes_with_gdb() {
    if let Some(gdb) = gdb() {
        debug_crash(Some(gdb), "c-gdb");
    }
}

/// A panic of Rust is not a signal: it ends the program by itself.
fn debug_panic(adapter: Option<adapters::Adapter>, name: &str) {
    let (dir, _) = program(
        name,
        "Cargo.toml",
        "[package]\nname = \"price\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n",
    );
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let file = dir.join("src/main.rs");
    std::fs::write(
        &file,
        "fn price(shelf: &[i32], at: usize) -> i32 {\n    shelf[at]\n}\n\nfn main() {\n    for given in std::env::args().skip(1) {\n        println!(\"[{given}]\");\n    }\n    println!(\"{}\", price(&[1, 2], std::env::args().count()));\n}\n",
    )
    .unwrap();
    let mut run = Errors::start(ready(&dir, &file, adapter), Language::Rust, false);
    let (fault, line) = run.next(&file);
    assert_eq!((fault.cause, line), (Cause::Panic, 2), "{fault:?}");
    assert_eq!(
        faults::written(run.wrote.lines()).as_deref(),
        Some("index out of bounds: the len is 2 but the index is 7")
    );
    run.was_given_all();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs lldb-dap or gdb"]
fn a_rust_program_stops_where_it_panics() {
    debug_panic(None, "rust");
}

#[test]
#[ignore = "needs gdb 14 or later"]
fn a_rust_program_stops_where_it_panics_with_gdb() {
    if let Some(gdb) = gdb() {
        debug_panic(Some(gdb), "rust-gdb");
    }
}

#[test]
#[ignore = "needs Rythme"]
fn a_rythme_program_stops_on_its_error() {
    let text = "fn price(shelf, at)\n  shelf[at]\nend\n\nprint(args())\nprint(price([1 2], len(args())))\n";
    let (dir, file) = program("rythme", "price.ry", text);
    let mut run = Errors::start(ready(&dir, &file, None), Language::Rythme, false);
    let (fault, line) = run.next(&file);
    assert_eq!(line, 2);
    assert!(fault.said.contains("out of range"), "{fault:?}");
    assert!(run.wrote.contains("\"Nora Petit\""), "{}", run.wrote);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder with the files of a project of Go in it.
fn go_project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let (dir, _) = program(name, files[0].0, files[0].1);
    for (file, text) in &files[1..] {
        let file = dir.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    dir
}

/// Every file under a folder.
fn all_files(folder: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            all.extend(all_files(&path));
        } else {
            all.push(path);
        }
    }
    all.sort();
    all
}

const GO_MOD: &str = "module example.com/shop\n\ngo 1.26\n";

/// The program is in two files, and the module is above it: a breakpoint in
/// one, its variables, a step into the other. Nothing stays in the project,
/// nor in the folder of VYRON.
#[test]
#[ignore = "needs Go and Delve"]
fn a_go_program_stops_at_a_breakpoint_and_goes_a_step_further() {
    let dir = go_project(
        "go",
        &[
            ("go.mod", GO_MOD),
            (
                "cmd/count/main.go",
                "package main\n\nimport \"fmt\"\n\nfunc main() {\n\ttotal := 0\n\tfor i := 1; i <= 4; i++ {\n\t\ttotal += i\n\t}\n\tfmt.Println(twice(total))\n}\n",
            ),
            (
                "cmd/count/twice.go",
                "package main\n\nfunc twice(n int) int {\n\treturn 2 * n\n}\n",
            ),
        ],
    );
    let before = all_files(&dir);
    let file = dir.join("cmd/count/main.go");
    let plan = ready(&dir, &file, None);
    let built = PathBuf::from(plan.launch["program"].as_str().unwrap());
    assert!(built.is_file());
    stops_and_shows_total(plan, &file, 10);
    assert!(!built.exists());

    let plan = ready(&dir, &dir.join("cmd/count/twice.go"), None);
    let built = PathBuf::from(plan.launch["program"].as_str().unwrap());
    let mut session = Session::start_for(&plan, || {}).unwrap();
    let mut seen = Vec::new();
    let kind = plan.adapter.kind;
    let init = session.request("initialize", adapters::initialize_arguments(kind, "en"));
    let able = answer(&mut session, &mut seen, init);
    let launch = session.request("launch", plan.launch.clone());
    let pid = event(&mut session, &mut seen, "process")["systemProcessId"].clone();
    event(&mut session, &mut seen, "initialized");
    let set = session.request(
        "setBreakpoints",
        json!({ "source": { "path": file }, "breakpoints": [{ "line": 10 }] }),
    );
    answer(&mut session, &mut seen, set);
    configured(
        &mut session,
        &mut seen,
        kind,
        &able,
        &plan.launch,
        Some(launch),
    );
    let mut thread = event(&mut session, &mut seen, "stopped")["threadId"].clone();
    let step = session.request("stepIn", json!({ "threadId": thread }));
    answer(&mut session, &mut seen, step);
    let stopped = event(&mut session, &mut seen, "stopped");
    assert_eq!(faults::reason(kind, &stopped), "step");
    thread = stopped["threadId"].clone();
    let trace = session.request("stackTrace", json!({ "threadId": thread, "levels": 20 }));
    let trace = answer(&mut session, &mut seen, trace);
    let top = &trace["stackFrames"][0];
    assert_eq!(
        (&top["name"], &top["line"]),
        (&json!("main.twice"), &json!(3))
    );
    // The session ends while the program is stopped: both go.
    drop(session);
    drop(plan);
    assert!(!built.exists());
    if cfg!(target_os = "linux") {
        let there = PathBuf::from(format!("/proc/{pid}"));
        let start = Instant::now();
        while there.exists() {
            assert!(start.elapsed() < Duration::from_secs(10), "it still runs");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    assert_eq!(all_files(&dir), before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a program of Go panics with, once it wrote its arguments.
fn go_panics(name: &str, body: &str) -> (Fault, i64) {
    let text = format!(
        "package main\n\nimport (\n\t\"fmt\"\n\t\"os\"\n)\n\nfunc main() {{\n\tfor _, given := range os.Args[1:] {{\n\t\tfmt.Printf(\"[%s]\\n\", given)\n\t}}\n\tdefer fmt.Println(\"no more\")\n{body}}}\n\ntype tea struct{{ Name string }}\n"
    );
    let dir = go_project(name, &[("go.mod", GO_MOD), ("main.go", &text)]);
    let file = dir.join("main.go");
    let mut run = Errors::start(ready(&dir, &file, None), Language::Go, false);
    let told = run.next(&file);
    run.was_given_all();
    let _ = std::fs::remove_dir_all(&dir);
    told
}

#[test]
#[ignore = "needs Go and Delve"]
fn a_go_program_stops_where_it_panics() {
    let long = "a price that takes many words to be told, far more than Delve writes at once";
    let shelf = "\tshelf := []int{1, 2}\n\tfmt.Println(shelf[len(os.Args)-1])\n";
    let custom = "\tpanic(tea{\"green\"})\n";
    let empty = "\tvar prices map[string]int\n\tprices[\"tea\"] = 3\n";
    for (name, body, line, said) in [
        (
            "go-index",
            shelf,
            14,
            "panic: runtime error: index out of range [6] with length 2".to_owned(),
        ),
        (
            "go-long",
            &format!("\tpanic(\"{long}\")\n"),
            13,
            format!("panic: {long}"),
        ),
        (
            "go-custom",
            custom,
            13,
            "panic: main.tea {Name: \"green\"}".to_owned(),
        ),
        (
            "go-map",
            empty,
            14,
            "panic: assignment to entry in nil map".to_owned(),
        ),
    ] {
        let (fault, at) = go_panics(name, body);
        assert_eq!((fault.cause, fault.said, at), (Cause::Other, said, line));
    }
    // Every part of the program waits for another: Delve names none.
    let (fault, line) = go_panics("go-asleep", "\t<-make(chan int)\n");
    assert_eq!(
        fault.said,
        "fatal error: all goroutines are asleep - deadlock!"
    );
    assert_eq!(line, 13);
}

/// The tests of a package, in a module that a workspace holds and that uses
/// another one of it: they stop in the test that panics. The arguments are
/// those of the program of the tests.
#[test]
#[ignore = "needs Go and Delve"]
fn the_tests_of_a_go_package_are_debugged() {
    let dir = go_project(
        "go-tests",
        &[
            ("go.work", "go 1.26\n\nuse (\n\t./price\n\t./shop\n)\n"),
            ("price/go.mod", "module example.com/price\n\ngo 1.26\n"),
            (
                "price/price.go",
                "package price\n\nfunc Of(shelf []int, at int) int {\n\treturn shelf[at]\n}\n",
            ),
            ("shop/go.mod", GO_MOD),
            (
                "shop/till_test.go",
                "package shop\n\nimport (\n\t\"testing\"\n\n\t\"example.com/price\"\n)\n\nfunc TestFirst(t *testing.T) { t.Fatal(\"not asked\") }\n\nfunc TestLast(t *testing.T) {\n\tprice.Of([]int{1}, 4)\n}\n",
            ),
        ],
    );
    let before = all_files(&dir);
    let file = dir.join("shop/till_test.go");
    let args = vec!["-test.run=TestLast".to_owned()];
    let plan = adapters::prepare(
        &file,
        Language::Go,
        Some(&dir),
        &args,
        &mut |l| eprintln!("{l}"),
        &Default::default(),
    )
    .unwrap_or_else(|p| panic!("{p:?}"));
    assert_eq!(plan.cwd, dir.join("shop"));
    let mut run = Errors::start(plan, Language::Go, false);
    let (fault, line) = run.next(&dir.join("price/price.go"));
    assert_eq!(
        fault.said,
        "panic: runtime error: index out of range [4] with length 1"
    );
    assert_eq!(line, 4);
    assert!(run.wrote.contains("=== RUN   TestLast"), "{}", run.wrote);
    assert!(!run.wrote.contains("not asked"), "{}", run.wrote);
    drop(run);
    assert_eq!(all_files(&dir), before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A small program without a module, as those tried on the side.
#[test]
#[ignore = "needs Go and Delve"]
fn a_go_file_without_a_module_is_debugged() {
    let (dir, file) = program(
        "go-alone",
        "count.go",
        "package main\n\nfunc main() {\n\ttotal := 0\n\tfor i := range 5 {\n\t\ttotal += i\n\t}\n\tprintln(total)\n}\n",
    );
    stops_and_shows_total(ready(&dir, &file, None), &file, 8);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the compiler refuses is told, and nothing is left behind.
#[test]
#[ignore = "needs Go and Delve"]
fn a_go_program_that_does_not_build_says_why() {
    let text = "package main\n\nfunc main() {\n\tprintln(price)\n}\n";
    let dir = go_project("go-wrong", &[("go.mod", GO_MOD), ("main.go", text)]);
    let refused = adapters::prepare(
        &dir.join("main.go"),
        Language::Go,
        Some(&dir),
        &[],
        &mut |_| {},
        &Default::default(),
    );
    match refused {
        Err(adapters::Problem::Build(said)) => assert!(said.contains("undefined: price"), "{said}"),
        other => panic!("{other:?}"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}
