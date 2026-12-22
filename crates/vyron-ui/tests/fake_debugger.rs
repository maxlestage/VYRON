//! With a debugger that is the test program itself (see `fake`):
//!
//! - one that does not answer: VYRON says so and the session ends, or
//!   goes on when what was not answered was only the call stack;
//! - one that answers the call stack of an older stop after that of the
//!   newer one: the older answer is dropped;
//! - when the first scope is empty, the next one opens;
//! - Pause names a thread of the program, that the debugger gives.
//!
//! This test program is also the debugger: it runs without the test
//! harness, so that what it writes is only the protocol.

#[path = "../../vyron-dap/tests/fake/mod.rs"]
mod fake;

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{Queryable, by};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vyron_core::{CommandId, Locale};
use vyron_dap::adapters::Kind;
use vyron_ui::{Options, Workbench};

const PROGRAM: &str = "int main(void) {\n    int a = 1;\n    int b = 2;\n    int c = 3;\n    int d = 4;\n    int e = 5;\n    return a + b + c + d + e;\n}\n";

/// A project with `main.c`, debugged by the fake debugger in `scenario`.
fn project(scenario: &str, within: Duration) -> (PathBuf, Harness<'static, Workbench>) {
    project_of(Kind::Lldb, scenario, within)
}

/// The same, the fake debugger taken for a debugger of this kind.
fn project_of(
    kind: Kind,
    scenario: &str,
    within: Duration,
) -> (PathBuf, Harness<'static, Workbench>) {
    let dir = std::env::temp_dir().join(format!(
        "vyron-ui-fake-dap-{scenario}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    std::fs::write(dir.join("main.c"), PROGRAM).unwrap();
    std::fs::write(dir.join("fake-dap.txt"), scenario).unwrap();
    let adapter = dir.join(format!("fake-dap{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(std::env::current_exe().unwrap(), &adapter).unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![dir.join("main.c")],
        ..Options::default()
    });
    wb.change_settings(|s| {
        s.appearance.locale = Some(Locale::En);
        s.editor.cursor_blink = false;
    });
    wb.use_debug_adapter_of(kind, adapter, dir.clone(), within);
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the file", |h| {
        h.state().active_document().is_some()
    });
    (dir, h)
}

/// Draws until `done`, for at most twenty seconds.
fn until(
    h: &mut Harness<'static, Workbench>,
    what: &str,
    done: impl Fn(&Harness<'static, Workbench>) -> bool,
) {
    let start = Instant::now();
    while !done(h) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "waited too long: {what}"
        );
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Draws for a while.
fn settle(h: &mut Harness<'static, Workbench>, millis: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(millis) {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn shows(h: &Harness<'static, Workbench>, text: &str) -> bool {
    h.query(by().label_contains(text)).is_some()
}

fn caret_line(h: &Harness<'static, Workbench>) -> usize {
    h.state()
        .active_document()
        .unwrap()
        .buffer
        .caret_position()
        .0
}

fn a_debugger_that_never_launches_is_left() {
    let (dir, mut h) = project("hang-launch", Duration::from_millis(500));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the time out", |h| {
        shows(h, "did not answer “launch” within 0.5 s")
    });
    until(&mut h, "the end of the session", |h| {
        shows(h, "Debugging session ended.")
    });
    let _ = std::fs::remove_dir_all(dir);
}

fn a_call_stack_that_never_comes_does_not_stop_the_session() {
    let (dir, mut h) = project("hang-stack", Duration::from_millis(500));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the stop", |h| shows(h, "Paused: breakpoint"));
    until(&mut h, "the time out", |h| {
        shows(h, "did not answer “stackTrace” within 0.5 s")
    });
    // The program can still go on.
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "it runs again", |h| shows(h, "Running"));
    assert!(!shows(&h, "Debugging session ended."));
    let _ = std::fs::remove_dir_all(dir);
}

fn the_call_stack_of_an_older_stop_is_dropped() {
    let (dir, mut h) = project("stale", Duration::from_secs(20));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the stop", |h| shows(h, "Paused: breakpoint"));
    // The call stack of this stop is held by the debugger; a step further.
    settle(&mut h, 200);
    h.state_mut().run(CommandId::StepOver);
    until(&mut h, "the step", |h| shows(h, "where = stop2"));
    // Then comes the answer of the first stop: it must change nothing.
    settle(&mut h, 600);
    assert!(shows(&h, "Paused: step"));
    assert!(shows(&h, "where = stop2"));
    assert!(!shows(&h, "stop1"), "the older stop came back");
    assert_eq!(caret_line(&h), 5, "the line of the second stop");
    let _ = std::fs::remove_dir_all(dir);
}

fn pause_names_a_thread_of_the_program() {
    let (dir, mut h) = project("running", Duration::from_secs(20));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "it runs", |h| shows(h, "Running"));
    h.state_mut().run(CommandId::PauseDebugging);
    until(&mut h, "the pause", |h| shows(h, "Paused: pause"));
    assert!(!shows(&h, "unknown thread"));
    until(&mut h, "the line", |h| shows(h, "where = stop1"));
    // On again, and paused again: the thread is known now.
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "it runs again", |h| shows(h, "Running"));
    h.state_mut().run(CommandId::PauseDebugging);
    until(&mut h, "the pause again", |h| shows(h, "where = stop2"));
    let _ = std::fs::remove_dir_all(dir);
}

/// A script stopped outside of its functions has no local: its variables
/// were hidden in a closed scope.
fn the_next_scope_opens_when_the_first_is_empty() {
    let (dir, mut h) = project("empty-locals", Duration::from_secs(20));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the variables", |h| shows(h, "where = stop1"));
    assert!(shows(&h, "Globals"));
    let _ = std::fs::remove_dir_all(dir);
}

/// GDB 16 and later start the program at `configurationDone`, and refuse it
/// before `launch`: GDB 17 never stopped at a breakpoint.
fn gdb_is_asked_to_launch_before_the_configuration_ends() {
    let (dir, mut h) = project_of(Kind::Gdb, "gdb", Duration::from_secs(5));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the stop", |h| shows(h, "Paused: breakpoint"));
    assert!(!shows(&h, "launch or attach not specified"));
    let _ = std::fs::remove_dir_all(dir);
}

/// A configuration refused ends the session and says why, rather than
/// waiting for a program that will never start.
fn a_refused_configuration_ends_the_session() {
    let (dir, mut h) = project("refuse-configuration", Duration::from_secs(30));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the reason", |h| {
        shows(h, "the breakpoints could not be read")
    });
    until(&mut h, "the end of the session", |h| {
        shows(h, "Debugging session ended.")
    });
    let _ = std::fs::remove_dir_all(dir);
}

fn main() {
    fake::serve_if_asked();
    let tests: [(&str, fn()); 7] = [
        (
            "the_next_scope_opens_when_the_first_is_empty",
            the_next_scope_opens_when_the_first_is_empty,
        ),
        (
            "gdb_is_asked_to_launch_before_the_configuration_ends",
            gdb_is_asked_to_launch_before_the_configuration_ends,
        ),
        (
            "a_refused_configuration_ends_the_session",
            a_refused_configuration_ends_the_session,
        ),
        (
            "a_debugger_that_never_launches_is_left",
            a_debugger_that_never_launches_is_left,
        ),
        (
            "a_call_stack_that_never_comes_does_not_stop_the_session",
            a_call_stack_that_never_comes_does_not_stop_the_session,
        ),
        (
            "the_call_stack_of_an_older_stop_is_dropped",
            the_call_stack_of_an_older_stop_is_dropped,
        ),
        (
            "pause_names_a_thread_of_the_program",
            pause_names_a_thread_of_the_program,
        ),
    ];
    // A name given on the command line runs only the tests that contain it.
    let filter: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let (mut passed, mut failed) = (0, 0);
    for (name, test) in tests {
        if !filter.is_empty() && !filter.iter().any(|f| name.contains(f.as_str())) {
            continue;
        }
        let start = Instant::now();
        match std::panic::catch_unwind(test) {
            Ok(()) => {
                println!(
                    "test {name} ... ok ({:.1} s)",
                    start.elapsed().as_secs_f32()
                );
                passed += 1;
            }
            Err(_) => {
                println!("test {name} ... FAILED");
                failed += 1;
            }
        }
    }
    // The same line as the test harness, for the tools that read it.
    let verdict = if failed > 0 { "FAILED" } else { "ok" };
    println!("test result: {verdict}. {passed} passed; {failed} failed; 0 ignored");
    if failed > 0 {
        std::process::exit(1);
    }
}
