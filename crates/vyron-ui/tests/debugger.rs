//! The debugger, driven as a person would. The session with a real
//! debugger is ignored by default (`cargo test -- --ignored` runs it).

use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vyron_core::{CommandId, Locale};
use vyron_ui::{Options, Workbench};

const PROGRAM: &str = "#include <stdio.h>\n\nint main(void) {\n    int total = 0;\n    for (int i = 1; i <= 4; i++) {\n        total += i;\n    }\n    printf(\"%d\\n\", total);\n    return 0;\n}\n";

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-ui-debug-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("count.c"), PROGRAM).unwrap();
    dir
}

fn harness(dir: &std::path::Path) -> Harness<'static, Workbench> {
    harness_on(dir, "count.c")
}

/// The window with one file of a folder open.
fn harness_on(dir: &std::path::Path, file: &str) -> Harness<'static, Workbench> {
    let mut wb = Workbench::new(Options {
        folder: Some(dir.to_path_buf()),
        files: vec![dir.join(file)],
        ..Options::default()
    });
    wb.change_settings(|s| {
        s.appearance.locale = Some(Locale::En);
        s.editor.cursor_blink = false;
    });
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |h| {
        h.state().active_document().is_some()
    });
    h
}

/// Draws until `done`, for at most a minute.
fn until(
    h: &mut Harness<'static, Workbench>,
    what: &str,
    done: impl Fn(&Harness<'static, Workbench>) -> bool,
) {
    let start = Instant::now();
    while !done(h) {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "waited too long: {what}; on screen: {}",
            on_screen(h)
        );
        h.state_mut().wait_until_idle();
        // A spinner may turn meanwhile: the window never settles.
        h.step();
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// What the window shows, to tell why a wait came to nothing: the debugger
/// writes there what went wrong.
fn on_screen(h: &Harness<'static, Workbench>) -> String {
    h.query_all(by())
        .filter_map(|n| {
            let node = n.accesskit_node();
            // A text has a value, a button a label.
            node.label().or_else(|| node.value())
        })
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" | ")
}

fn breakpoints(h: &Harness<'static, Workbench>) -> Vec<usize> {
    h.state().active_document().unwrap().breakpoints.lines()
}

fn caret_line(h: &Harness<'static, Workbench>) -> usize {
    h.state()
        .active_document()
        .unwrap()
        .buffer
        .caret_position()
        .0
}

fn go_to_line(h: &mut Harness<'static, Workbench>, line: usize) {
    h.state_mut().run(CommandId::GoToLine);
    h.run();
    h.event(Event::Text(line.to_string()));
    h.key_press(Key::Enter);
    h.run();
}

#[test]
fn breakpoints_sit_on_their_lines_as_the_text_changes() {
    let dir = folder("marks");
    let mut h = harness(&dir);
    go_to_line(&mut h, 6);
    h.key_press(Key::F9);
    h.run();
    go_to_line(&mut h, 8);
    h.key_press(Key::F9);
    h.run();
    assert_eq!(breakpoints(&h), [5, 7]);
    // Two lines above both: they go down with their code.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Home);
    h.key_press(Key::Enter);
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(breakpoints(&h), [7, 9]);
    // F9 again on one takes it away.
    go_to_line(&mut h, 10);
    h.key_press(Key::F9);
    h.run();
    assert_eq!(breakpoints(&h), [7]);
    // Undone, the lines go and the breakpoint comes back up.
    for _ in 0..6 {
        if h.state().active_document().unwrap().buffer.text() == PROGRAM {
            break;
        }
        h.state_mut().run(CommandId::Undo);
        h.run();
    }
    assert_eq!(breakpoints(&h), [5]);
    // It stays when the file closes and opens again.
    h.state_mut().run(CommandId::CloseTab);
    h.run();
    h.state_mut().open_path(dir.join("count.c"));
    until(&mut h, "the file again", |h| {
        h.state().active_document().is_some()
    });
    assert_eq!(breakpoints(&h), [5]);

    // The menu of the debugger, and its panel.
    h.get_by_label("Debug").click();
    h.run();
    h.get(by().label_contains("Remove All Breakpoints")).click();
    h.run();
    assert!(breakpoints(&h).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_document_without_a_file_cannot_be_debugged() {
    let dir = folder("untitled");
    let mut h = harness(&dir);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.key_press(Key::F5);
    h.run();
    h.run();
    assert!(
        h.query(by().label_contains("Open and save the file to debug first"))
            .is_some()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs a C compiler and lldb-dap or gdb"]
fn a_c_program_stops_at_its_breakpoint() {
    let dir = folder("session");
    let mut h = harness(&dir);
    go_to_line(&mut h, 8);
    h.key_press(Key::F9);
    h.run();

    // F5: compiled, started, stopped at the breakpoint; its variables shown.
    h.key_press(Key::F5);
    until(&mut h, "the stop", |h| {
        h.query(by().label_contains("total = 10")).is_some()
    });
    assert_eq!(caret_line(&h), 7);
    assert!(h.query(by().label_contains("Paused: breakpoint")).is_some());
    assert!(h.query_all(by().label_contains("main")).next().is_some());

    // F10: a step further.
    h.key_press(Key::F10);
    until(&mut h, "the step", |h| caret_line(h) == 8);
    assert!(h.query(by().label_contains("Paused: step")).is_some());

    // F5: the program goes to its end; what it printed is in the console.
    h.key_press(Key::F5);
    until(&mut h, "the end", |h| {
        h.query(by().label_contains("exited with code 0")).is_some()
    });
    assert!(h.query_all_by_label("10").next().is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// Six times round, in a language whose debugger leaves something to VYRON to
/// judge: when `i` is 2, a line that only writes, from the third time `i` is
/// more than 2.
fn stops_only_when_asked(name: &str, file: &str, text: &str) {
    use vyron_ui::debug::When;
    let dir = folder(name);
    std::fs::write(dir.join(file), text).unwrap();
    let mut h = harness_on(&dir, file);
    let when = |condition: &str, hits, says: &str| When {
        condition: condition.into(),
        hits,
        says: says.into(),
    };
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.breakpoints.set(1, when("i == 2", 0, ""));
    doc.breakpoints.set(2, when("i > 0", 2, "i is {i}"));
    doc.breakpoints.set(3, when("i > 2", 3, ""));
    h.key_press(Key::F5);
    for (line, i) in [(1, 2), (3, 5), (3, 6)] {
        until(&mut h, "the stop", |h| {
            let value = format!("i = {i}");
            h.query(by().label_contains("Paused: breakpoint")).is_some()
                && h.query_all(by().label_contains(&value)).next().is_some()
        });
        assert_eq!(caret_line(&h), line);
        h.key_press(Key::F5);
        h.step();
    }
    until(&mut h, "the end", |h| {
        h.query(by().label_contains("exited with code 0")).is_some()
    });
    for i in 1..=6 {
        let wrote = h.query_all_by_label(&format!("i is {i}")).next().is_some();
        assert_eq!(wrote, i > 1, "{i}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs Rythme"]
fn a_rythme_program_stops_only_when_asked() {
    let text = "for i in 1..6 do\n  a = i\n  b = i\n  c = i\nend\nprint(\"done\")\n";
    stops_only_when_asked("rythme-when", "rounds.ry", text);
}

#[test]
#[ignore = "needs Python with debugpy"]
fn a_python_program_stops_only_when_asked() {
    let text = "for i in range(1, 7):\n    a = i\n    b = i\n    c = i\nprint(\"done\")\n";
    stops_only_when_asked("python-when", "rounds.py", text);
}

#[test]
#[ignore = "needs Node"]
fn a_javascript_program_stops_only_when_asked() {
    let text = "for (let i = 1; i < 7; i++) {\n  const a = i;\n  const b = i;\n  const c = i;\n}\nconsole.log(\"done\");\n";
    stops_only_when_asked("javascript-when", "rounds.js", text);
}

#[test]
#[ignore = "needs Node"]
fn a_typescript_program_stops_only_when_asked() {
    let text = "for (let i: number = 1; i < 7; i++) {\n  const a: number = i;\n  const b: number = i;\n  const c: number = i;\n}\nconsole.log(\"done\");\n";
    stops_only_when_asked("typescript-when", "rounds.ts", text);
}

/// Types the arguments of the program in the panel, starts it, and waits
/// until it stops on its error: told at its line, with what it was given.
fn stops_on_its_error(name: &str, file: &str, text: &str, line: usize, said: &str) {
    let dir = folder(name);
    std::fs::write(dir.join(file), text).unwrap();
    let mut h = harness_on(&dir, file);
    h.state_mut().run(CommandId::ShowDebugger);
    h.run();
    let field = egui::Id::unique("vyron-debug-arguments");
    h.ctx.memory_mut(|m| m.request_focus(field));
    h.step();
    h.event(Event::Text("--name \"Nora Petit\"".into()));
    h.step();
    h.key_press(Key::F5);
    until(&mut h, "the error", |h| {
        let error = &h.state().active_document().unwrap().view.inline_error;
        error.as_ref().is_some_and(|(_, told)| told.contains(said))
    });
    let error = h
        .state()
        .active_document()
        .unwrap()
        .view
        .inline_error
        .clone();
    assert_eq!(error.map(|(at, _)| at + 1), Some(line));
    assert_eq!(caret_line(&h) + 1, line);
    assert!(
        h.query(by().label_contains("Stopped on an error"))
            .is_some()
    );
    until(&mut h, "what it was given", |h| {
        h.query_all_by_label("given Nora Petit").next().is_some()
    });
    h.key_press_modifiers(Modifiers::SHIFT, Key::F5);
    until(&mut h, "the end", |h| {
        h.query(by().label_contains("Debugging session ended"))
            .is_some()
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs Python with debugpy"]
fn a_python_program_stops_on_its_error() {
    stops_on_its_error(
        "python-error",
        "price.py",
        "import sys\n\nprint(\"given\", sys.argv[2])\nprices = {\"tea\": 3}\nprint(prices[sys.argv[2]])\n",
        5,
        "KeyError: 'Nora Petit'",
    );
}

#[test]
#[ignore = "needs Node"]
fn a_javascript_program_stops_on_its_error() {
    stops_on_its_error(
        "javascript-error",
        "price.js",
        "console.log(\"given\", process.argv[3]);\nconst prices = { tea: { cents: 3 } };\nconst price = prices[process.argv[3]];\nconsole.log(price.cents);\n",
        4,
        "TypeError: Cannot read properties of undefined (reading 'cents')",
    );
}

#[test]
#[ignore = "needs Go and Delve"]
fn a_go_program_stops_on_its_error() {
    stops_on_its_error(
        "go-error",
        "price.go",
        "package main\n\nimport (\n\t\"fmt\"\n\t\"os\"\n)\n\nfunc main() {\n\tfmt.Println(\"given\", os.Args[2])\n\tprices := []int{3}\n\tfmt.Println(prices[len(os.Args)])\n}\n",
        11,
        "panic: runtime error: index out of range [3] with length 1",
    );
}

#[test]
#[ignore = "needs a C++ compiler and lldb-dap or gdb"]
fn a_cpp_program_stops_on_its_error() {
    stops_on_its_error(
        "cpp-error",
        "price.cpp",
        "#include <iostream>\n#include <vector>\n\nint main(int count, char** given) {\n    std::cout << \"given \" << given[2] << std::endl;\n    std::vector<int> prices{3};\n    return prices.at(count);\n}\n",
        7,
        "out_of_range: ",
    );
}

/// The box ticked while the program runs acts at once, with GDB too, which
/// hears nothing while a program runs.
#[test]
#[ignore = "needs a C++ compiler and lldb-dap or gdb"]
fn a_running_cpp_program_stops_on_the_errors_it_catches_once_asked() {
    let dir = folder("cpp-runs");
    let text = "#include <chrono>\n#include <iostream>\n#include <stdexcept>\n#include <thread>\n\nint main() {\n    std::cout << \"open\" << std::endl;\n    for (int i = 0; i < 1200; i++) {\n        try {\n            throw std::runtime_error(\"none\");\n        } catch (const std::exception&) {\n        }\n        std::this_thread::sleep_for(std::chrono::milliseconds(50));\n    }\n}\n";
    std::fs::write(dir.join("runs.cpp"), text).unwrap();
    let mut h = harness_on(&dir, "runs.cpp");
    h.key_press(Key::F5);
    until(&mut h, "it runs", |h| {
        h.query_all_by_label("open").next().is_some()
    });
    h.get_by_label("Also stop on the errors the program catches")
        .click();
    until(&mut h, "the error", |h| {
        let error = &h.state().active_document().unwrap().view.inline_error;
        error.as_ref().is_some_and(|(line, _)| line + 1 == 10)
    });
    assert!(
        h.query(by().label_contains("Stopped on an error"))
            .is_some()
    );
    h.key_press_modifiers(Modifiers::SHIFT, Key::F5);
    until(&mut h, "the end", |h| {
        h.query(by().label_contains("Debugging session ended"))
            .is_some()
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// A program that counts for ever, started outside VYRON.
struct Counts(std::process::Child, std::sync::mpsc::Receiver<String>);

impl Drop for Counts {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Counts {
    fn start(program: &std::path::Path, args: &[&str], dir: &std::path::Path) -> Counts {
        use std::io::{BufRead, BufReader};
        let mut child = std::process::Command::new(program)
            .args(args)
            .current_dir(dir)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let (to, lines) = std::sync::mpsc::channel();
        let from = BufReader::new(child.stdout.take().unwrap());
        std::thread::spawn(move || {
            for line in from.lines().map_while(Result::ok) {
                let _ = to.send(line);
            }
        });
        let counts = Counts(child, lines);
        counts.goes_on();
        counts
    }

    fn goes_on(&self) {
        let _ = self.1.try_iter().count();
        for _ in 0..3 {
            let line = self.1.recv_timeout(Duration::from_secs(20));
            assert!(line.is_ok(), "it no longer counts");
        }
    }
}

/// Chosen in the list of the programs that run, it stops at a breakpoint,
/// and goes on once the session is stopped.
fn attaches(dir: PathBuf, file: &str, line: usize, shown: &str, counts: Counts) {
    let mut h = harness_on(&dir, file);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.breakpoints.set(line, Default::default());
    h.state_mut().run(CommandId::AttachDebugger);
    // The field of the list takes the keyboard.
    h.run();
    until(&mut h, "the list", |h| {
        h.query_all(by().label_contains(shown)).next().is_some()
            && h.query(by().label_contains("Looking for the running"))
                .is_none()
    });
    // By its number: another of the same name may run.
    h.event(Event::Text(counts.0.id().to_string()));
    h.run();
    h.key_press(Key::Enter);
    until(&mut h, "the stop", |h| {
        h.query(by().label_contains("Paused: breakpoint")).is_some()
            && h.query_all(by().label_contains("twice = "))
                .next()
                .is_some()
    });
    assert_eq!(caret_line(&h), line);
    assert!(
        h.query_all(by().label_contains(&format!("(number {})", counts.0.id())))
            .next()
            .is_some()
    );
    // Not started here, it is not started again.
    h.state_mut().run(CommandId::RestartDebugging);
    h.step();
    assert!(h.query(by().label_contains("Paused: breakpoint")).is_some());
    h.key_press_modifiers(Modifiers::SHIFT, Key::F5);
    until(&mut h, "the end", |h| {
        h.query_all(by().label_contains("Detached: "))
            .next()
            .is_some()
    });
    vyron_ui::debug::let_go(Duration::from_secs(20));
    counts.goes_on();
    drop(counts);
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs a C compiler and lldb-dap or gdb, on Linux or macOS"]
fn a_c_program_that_runs_is_debugged() {
    let dir = folder("attach-c");
    let text = "#include <stdio.h>\n#include <time.h>\n\nint main(void) {\n  struct timespec \
        pause = {0, 50000000};\n  for (int i = 0;; i++) {\n    int twice = i * 2;\n    \
        printf(\"%d\\n\", twice);\n    fflush(stdout);\n    nanosleep(&pause, 0);\n  }\n}\n";
    std::fs::write(dir.join("turn.c"), text).unwrap();
    let made = std::process::Command::new("cc")
        .args(["-g", "-O0", "turn.c", "-o", "turn"])
        .current_dir(&dir)
        .status();
    assert!(made.unwrap().success());
    let counts = Counts::start(&dir.join("turn"), &[], &dir);
    attaches(dir, "turn.c", 7, "turn", counts);
}

#[test]
#[ignore = "needs Node"]
fn a_javascript_program_that_runs_is_debugged() {
    let dir = folder("attach-js");
    let text = "let i = 0;\nsetInterval(() => {\n  const twice = i * 2;\n  console.log(twice);\n  \
        i += 1;\n}, 50);\n";
    std::fs::write(dir.join("turn.js"), text).unwrap();
    let node = vyron_core::process::which("node").unwrap();
    let counts = Counts::start(&node, &["--inspect-port=9351", "turn.js"], &dir);
    attaches(dir, "turn.js", 3, "turn.js", counts);
}
