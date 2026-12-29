//! With a debugger that is the test program itself (see `fake`):
//!
//! - one that does not answer: VYRON says so and the session ends, or
//!   goes on when what was not answered was only the call stack;
//! - one that answers the call stack of an older stop after that of the
//!   newer one: the older answer is dropped;
//! - when the first scope is empty, the next one opens;
//! - Pause names a thread of the program, that the debugger gives;
//! - one that hears nothing while the program runs is told all the same,
//!   and a program that runs is not ended for an answer that never came;
//! - an error is told in words where the program stopped, whatever the
//!   debugger says of it; the arguments typed reach the program;
//! - a breakpoint with a condition is judged by VYRON when the debugger does
//!   not know what one is.
//!
//! This test program is also the debugger: it runs without the test
//! harness, so that what it writes is only the protocol.

mod apart;
#[path = "../../vyron-dap/tests/fake/mod.rs"]
mod fake;

use egui::{Event, Key, PointerButton, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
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
    project_with(kind, "main.c", scenario, within)
}

/// The same, with this file.
fn project_with(
    kind: Kind,
    file: &str,
    scenario: &str,
    within: Duration,
) -> (PathBuf, Harness<'static, Workbench>) {
    // One for each test: Windows keeps the program of a debugger that a test
    // which failed left running.
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "vyron-ui-fake-dap-{scenario}-{}-{made}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    std::fs::write(dir.join(file), PROGRAM).unwrap();
    std::fs::write(dir.join("fake-dap.txt"), scenario).unwrap();
    let adapter = dir.join(format!("fake-dap{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(std::env::current_exe().unwrap(), &adapter).unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![dir.join(file)],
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

/// Draws until `done`, for at most forty seconds.
fn until(
    h: &mut Harness<'static, Workbench>,
    what: &str,
    done: impl Fn(&Harness<'static, Workbench>) -> bool,
) {
    let start = Instant::now();
    while !done(h) {
        if start.elapsed() > Duration::from_secs(40) {
            let shown: Vec<_> = (h.query_all(by().label_contains("")))
                .filter_map(|node| node.accesskit_node().label())
                .collect();
            panic!("waited too long: {what}. The window shows: {shown:?}");
        }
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
/// before `launch`: GDB 17 never stopped at a breakpoint. GDB 14 does not
/// refuse it, but then never starts the program.
fn gdb_is_asked_to_launch_before_the_configuration_ends() {
    for scenario in ["gdb", "gdb-14"] {
        let (dir, mut h) = project_of(Kind::Gdb, scenario, Duration::from_secs(5));
        h.state_mut().run(CommandId::StartDebugging);
        until(&mut h, "the stop", |h| shows(h, "Paused: breakpoint"));
        assert!(!shows(&h, "launch or attach not specified"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// GDB 15 hears nothing while the program runs. What the person asks
/// meanwhile is told all the same: the program pauses for it and goes on,
/// without a word. And it runs longer than any answer is waited for.
fn what_is_asked_while_the_program_runs_is_told_to_gdb() {
    let within = Duration::from_secs(1);
    let (dir, mut h) = project_with(Kind::Gdb, "main.cpp", "gdb-runs", within);
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "it runs", |h| shows(h, "Running"));
    settle(&mut h, 1500);
    assert!(!shows(&h, "did not answer"));
    assert!(!shows(&h, "Debugging session ended."));

    h.get_by_label("Also stop on the errors the program catches")
        .click();
    until(&mut h, "the errors", |h| {
        shows(h, "filters [\"throw\"]") && shows(h, "goes on")
    });
    assert!(shows(&h, "asked while it runs"));
    h.state_mut().run(CommandId::ToggleBreakpoint);
    until(&mut h, "the breakpoint", |h| {
        shows(h, "breakpoints [{\"line\":1}]")
            && h.query_all(by().label_contains("goes on")).count() == 2
    });
    settle(&mut h, 200);
    assert!(shows(&h, "Running"));
    assert!(!shows(&h, "Paused"));

    // A pause of the person stays one.
    h.state_mut().run(CommandId::PauseDebugging);
    until(&mut h, "the pause", |h| shows(h, "Paused: pause"));
    settle(&mut h, 200);
    assert!(shows(&h, "Paused: pause"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Asked while the program starts, when GDB hears nothing and has not said
/// yet that it runs: it is told once that is known.
fn what_is_asked_while_the_program_starts_is_told_to_gdb() {
    let within = Duration::from_secs(5);
    let (dir, mut h) = project_with(Kind::Gdb, "main.cpp", "gdb-runs-late", within);
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "it starts", |h| {
        shows(h, "Also stop on the errors the program catches") && shows(h, "Starting main.cpp")
    });
    // The program is started, and nothing says so.
    settle(&mut h, 300);
    h.get_by_label("Also stop on the errors the program catches")
        .click();
    until(&mut h, "the errors", |h| {
        shows(h, "filters [\"throw\"]") && shows(h, "goes on")
    });
    assert!(shows(&h, "asked while it runs"));
    let _ = std::fs::remove_dir_all(dir);
}

/// LLDB can lock itself when it is asked to stop at the errors while the
/// program runs: it is asked at a pause, and still answers after.
fn the_errors_are_never_asked_of_lldb_while_the_program_runs() {
    let within = Duration::from_secs(5);
    let (dir, mut h) = project_with(Kind::Lldb, "main.cpp", "lldb-runs", within);
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "it runs", |h| shows(h, "Running"));
    settle(&mut h, 300);
    h.get_by_label("Also stop on the errors the program catches")
        .click();
    until(&mut h, "the errors", |h| {
        shows(h, "filters [\"throw\"]") && shows(h, "goes on")
    });
    assert!(!shows(&h, "asked while it runs"));
    settle(&mut h, 200);
    assert!(shows(&h, "Running"));
    h.state_mut().run(CommandId::PauseDebugging);
    until(&mut h, "the pause", |h| shows(h, "Paused: pause"));
    // Stopped already: told at once, and it stays stopped.
    h.get_by_label("Also stop on the errors the program catches")
        .click();
    until(&mut h, "the errors", |h| shows(h, "filters []"));
    settle(&mut h, 200);
    assert!(shows(&h, "Paused: pause"));
    let _ = std::fs::remove_dir_all(dir);
}

/// The program runs: it is not ended because the debugger never answered
/// the end of the configuration.
fn a_program_that_runs_is_not_ended_for_a_missing_answer() {
    let (dir, mut h) = project("no-configured", Duration::from_millis(500));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "it runs", |h| shows(h, "Running"));
    settle(&mut h, 1000);
    assert!(shows(&h, "Running"));
    assert!(!shows(&h, "Debugging session ended."));
    let _ = std::fs::remove_dir_all(dir);
}

/// What an exception says may hold anything, the name of a signal too.
fn an_error_that_names_a_signal_is_told_as_it_is() {
    let (dir, mut h) = project_of(
        Kind::Debugpy,
        "crash-names-a-signal",
        Duration::from_secs(20),
    );
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the stop", |h| shows(h, "Stopped on an error"));
    until(&mut h, "its line", |h| {
        the_error_of_the_editor(h).is_some_and(|(_, said)| {
            said == "CalledProcessError: './shop' died with <Signals.SIGINT: 2>."
        })
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// A configuration refused ends the session and says why, rather than
/// waiting for a program that will never start.
fn a_refused_configuration_ends_the_session() {
    // The second never answers `launch`: it is not waited for.
    for scenario in ["refuse-configuration", "refuse-alone"] {
        let (dir, mut h) = project(scenario, Duration::from_secs(30));
        h.state_mut().run(CommandId::StartDebugging);
        until(&mut h, "the reason", |h| {
            shows(h, "the breakpoints could not be read")
        });
        until(&mut h, "the end of the session", |h| {
            shows(h, "Debugging session ended.")
        });
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// LLDB without its server refuses the end of the configuration, then
/// `launch`: only the second says what is missing, and it is told.
fn the_reason_that_comes_second_is_told() {
    let (dir, mut h) = project("refuse-both", Duration::from_secs(30));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the end of the session", |h| {
        shows(h, "Debugging session ended.")
    });
    assert!(shows(&h, "launch: could not find 'lldb-server-22.1.8'"));
    assert!(!shows(&h, "already running"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Types in the field of the arguments, in the panel of the debugger.
fn type_arguments(h: &mut Harness<'static, Workbench>, text: &str) {
    h.state_mut().run(CommandId::ShowDebugger);
    settle(h, 100);
    let field = egui::Id::unique("vyron-debug-arguments");
    h.ctx.memory_mut(|m| m.request_focus(field));
    h.step();
    h.event(egui::Event::Text(text.to_owned()));
    h.step();
}

fn the_error_of_the_editor(h: &Harness<'static, Workbench>) -> Option<(usize, String)> {
    let doc = h.state().active_document()?;
    doc.view.inline_error.clone()
}

/// The program gets the arguments as they were typed, quotes and spaces,
/// and stops on its error: told in the panel, and at its line.
fn an_error_is_told_where_it_is_with_the_arguments_given() {
    let (dir, mut h) = project("crash", Duration::from_secs(20));
    type_arguments(&mut h, r#"--name "Nora Petit" 'say "hi"' C:\shop\ "" *"#);
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the stop", |h| shows(h, "Stopped on an error"));
    until(&mut h, "its line", |h| shows(h, "where = stop1"));
    for arg in [
        "[--name]",
        "[Nora Petit]",
        "[say \"hi\"]",
        r"[C:\shop\]",
        "[]",
        "[*]",
    ] {
        assert!(shows(&h, arg), "{arg}");
    }
    // The errors it catches are not asked for.
    assert!(shows(&h, "filters [\"uncaught\"]"));
    let said = "ValueError: no price for 'Nora Petit'";
    assert!(h.query_all(by().label_contains(said)).next().is_some());
    assert_eq!(the_error_of_the_editor(&h), Some((3, said.to_owned())));
    // It goes on: the error is no longer where it was.
    h.state_mut().run(CommandId::StepOver);
    until(&mut h, "the step", |h| shows(h, "where = stop2"));
    assert_eq!(the_error_of_the_editor(&h), None);
    h.state_mut().run(CommandId::StopDebugging);
    settle(&mut h, 100);
    let doc = h.state().active_document().unwrap();
    assert!(
        doc.view.inline_values.is_empty(),
        "values left in the editor"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// lldb-dap only knows the signal, and cuts what the program writes.
fn what_the_program_wrote_says_its_error() {
    let (dir, mut h) = project("crash-written", Duration::from_secs(20));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the error", |h| {
        the_error_of_the_editor(h)
            .is_some_and(|(_, said)| said == "std::out_of_range: no such shelf")
    });
    assert!(shows(&h, "The program stopped itself (SIGABRT)"));
    let _ = std::fs::remove_dir_all(dir);
}

/// The debugger that tells more only when asked, and GDB, which gives the
/// number of the signal.
fn an_error_without_a_word_is_asked_about() {
    for (kind, scenario, said) in [
        (Kind::Lldb, "crash-info", "KeyError: 'total'"),
        (
            Kind::Gdb,
            "crash-signal",
            "Access to forbidden memory (SIGSEGV)",
        ),
    ] {
        let (dir, mut h) = project_of(kind, scenario, Duration::from_secs(20));
        h.state_mut().run(CommandId::StartDebugging);
        until(&mut h, "the error", |h| {
            the_error_of_the_editor(h).is_some_and(|(_, told)| told == said)
        });
        assert!(shows(&h, "Stopped on an error"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Delve tells only that there was a panic, or cuts what it is about: it is
/// asked, and the error is said once, when it is known whole. It speaks on a
/// connection of its own.
fn a_panic_of_go_is_told_whole() {
    for (scenario, said) in [
        ("crash-go", "panic: no price for the tea"),
        ("crash-go-long", "panic: no price at all"),
        (
            "crash-go-asleep",
            "fatal error: all goroutines are asleep - deadlock!",
        ),
    ] {
        let within = Duration::from_secs(20);
        let (dir, mut h) = project_with(Kind::Delve, "main.go", scenario, within);
        h.state_mut().run(CommandId::StartDebugging);
        until(&mut h, "the error", |h| {
            the_error_of_the_editor(h).is_some_and(|(line, told)| (line, &told[..]) == (3, said))
        });
        assert!(shows(&h, "Stopped on an error"));
        // In the panel, and once in the console.
        let told = |said: &str| h.query_all(by().label_contains(said)).count();
        assert_eq!(told(said), told("Stopped on an error") + 1, "{scenario}");
        assert_eq!(told("no price a..."), 0);
        assert_eq!(told("dlv help"), 0);
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// What Delve needs is said in the words of VYRON.
fn a_go_too_old_for_its_debugger_is_told() {
    let within = Duration::from_secs(20);
    let (dir, mut h) = project_with(Kind::Delve, "main.go", "go-too-old", within);
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the reason", |h| {
        shows(h, "Go 1.24.7 is too old: the Delve debugger needs Go 1.26")
    });
    until(&mut h, "the end of the session", |h| {
        shows(h, "Debugging session ended.")
    });
    assert!(!shows(&h, "check-go-version"));
    let _ = std::fs::remove_dir_all(dir);
}

/// A Delve older than the way VYRON has it call leaves before a word.
fn a_debugger_of_go_too_old_to_call_is_told() {
    let within = Duration::from_secs(20);
    let (dir, mut h) = project_with(Kind::Delve, "main.go", "no-call-old", within);
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the reason", |h| {
        shows(
            h,
            "The Delve debugger is too old. To update it: go install github.com/go-delve/",
        )
    });
    until(&mut h, "the end of the session", |h| {
        shows(h, "Debugging session ended.")
    });
    assert!(!shows(&h, "unknown port"));
    let _ = std::fs::remove_dir_all(dir);
}

/// What the panel shows is what the program is given, also when the file
/// became the program, or its folder a module, since it was typed.
fn the_arguments_shown_are_given_to_a_program_of_go() {
    let main = "package main\n\nfunc main() {\n}\n";
    for (before, module_before) in [(main, false), ("", true)] {
        let within = Duration::from_secs(20);
        let (dir, mut h) = project_with(Kind::Delve, "main.go", "crash-go", within);
        let module = || std::fs::write(dir.join("go.mod"), "module shop\n").unwrap();
        if module_before {
            module();
        }
        std::fs::write(dir.join("main.go"), before).unwrap();
        type_arguments(&mut h, "--port 8080");
        std::fs::write(dir.join("main.go"), main).unwrap();
        module();
        // Then once more, from what was kept.
        for _ in 0..2 {
            h.state_mut().run(CommandId::StartDebugging);
            until(&mut h, "the stop", |h| shows(h, "Stopped on an error"));
            assert!(shows(&h, "[--port]") && shows(&h, "[8080]"), "{before:?}");
            assert!(h.query_all_by_value("--port 8080").next().is_some());
            h.state_mut().run(CommandId::StopDebugging);
            settle(&mut h, 100);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Nothing is known of the error, nor of its place: the panel says it.
fn an_error_without_a_call_stack_is_told() {
    let (dir, mut h) = project("crash-no-stack", Duration::from_secs(20));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the stop", |h| shows(h, "it gave no call stack"));
    assert!(shows(&h, "Stopped on an error"));
    assert!(shows(&h, "The program met an error"));
    assert!(!shows(&h, "Debugging session ended."));
    let _ = std::fs::remove_dir_all(dir);
}

/// A debugger without filters is not asked for them: some refuse to start.
fn a_debugger_without_filters_is_not_asked_for_them() {
    let (dir, mut h) = project("crash-no-filters", Duration::from_secs(20));
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the stop", |h| shows(h, "Stopped on an error"));
    settle(&mut h, 200);
    assert!(!shows(&h, "filters asked of a debugger that has none"));
    let _ = std::fs::remove_dir_all(dir);
}

/// A quote never closed: the program does not start with other arguments
/// than those meant.
fn a_quote_left_open_does_not_start_the_program() {
    let (dir, mut h) = project("breakpoints", Duration::from_secs(20));
    type_arguments(&mut h, "--name \"Nora");
    h.state_mut().run(CommandId::StartDebugging);
    settle(&mut h, 300);
    assert!(
        h.query_all(by().label_contains("quote is missing in the arguments"))
            .next()
            .is_some()
    );
    assert!(!shows(&h, "Debugging session ended."));
    assert!(!shows(&h, "Starting"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Writes in the field of this name.
fn write_in(h: &mut Harness<'static, Workbench>, field: &str, text: &str) {
    h.get(by().role(egui::accesskit::Role::TextInput).label(field))
        .focus();
    h.step();
    h.event(Event::Text(text.into()));
    h.step();
}

/// The debugger knows only plain breakpoints: VYRON asks it for the value of
/// each condition, and lets the program go on when it is not time to stop.
fn a_debugger_without_conditions_stops_only_when_asked() {
    use vyron_ui::debug::When;
    let (dir, mut h) = project("breakpoints", Duration::from_secs(20));
    let when = |condition: &str, hits, says: &str| When {
        condition: condition.into(),
        hits,
        says: says.into(),
    };
    let points = [
        (1, when("no", 0, "")),
        (2, when("", 0, "a is {a}")),
        (3, when("yes", 2, "")),
        (4, when("yes", 1, "")),
        (5, when("wrong", 0, "")),
    ];
    let doc = h.state_mut().active_document_mut().unwrap();
    for (line, when) in points {
        doc.breakpoints.set(line, when);
    }
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the condition that is true", |h| {
        shows(h, "Paused: breakpoint") && caret_line(h) > 0
    });
    assert_eq!(caret_line(&h), 4);
    assert!(h.query_all_by_label("a is {a}").next().is_some());
    // A condition that makes no sense stops there, and it is said why.
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the condition refused", |h| caret_line(h) == 5);
    until(&mut h, "why", |h| {
        shows(
            h,
            "Line 6, the condition of the breakpoint is not understood: no name wrong",
        )
    });
    h.state_mut().run(CommandId::StartDebugging);
    until(&mut h, "the end", |h| shows(h, "exited with code 0"));
    let _ = std::fs::remove_dir_all(dir);
}

/// A right click in the column of the breakpoints, on the first line.
fn right_click_in_the_margin(h: &mut Harness<'static, Workbench>) {
    let role = egui::accesskit::Role::MultilineTextInput;
    let text = h.get_by_role_and_label(role, "main.c").rect();
    let pos = text.min + vec2(18.0, 12.0);
    h.event(Event::PointerMoved(pos));
    settle(h, 800);
    assert!(shows(h, "Right click: a condition"));
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        });
        h.step();
    }
    settle(h, 100);
}

/// The card: a right click in the margin, or the command.
fn the_card_of_a_breakpoint_says_when_it_stops() {
    let (dir, mut h) = project("breakpoints", Duration::from_secs(20));
    let mark = |h: &Harness<'static, Workbench>| {
        let doc = h.state().active_document().unwrap();
        doc.breakpoints.marks.first().cloned()
    };
    // It opens at the first click, and nothing is written over it.
    right_click_in_the_margin(&mut h);
    assert!(shows(&h, "Breakpoint, line 1"));
    assert!(!shows(&h, "Right click: a condition"));
    assert!(!shows(&h, "Go to Definition"));
    // The keyboard is already in the first field.
    h.event(Event::Text("a > 1".into()));
    h.step();
    write_in(&mut h, "From pass number", "3x");
    write_in(&mut h, "Write this, without stopping", "a = {a}");
    h.key_press(Key::Enter);
    settle(&mut h, 100);
    let made = mark(&h).unwrap();
    assert_eq!(made.line, 0);
    assert_eq!(made.when.condition, "a > 1");
    assert_eq!(made.when.hits, 3);
    assert_eq!(made.when.says, "a = {a}");
    assert!(!shows(&h, "Breakpoint, line 1"));
    assert_eq!(h.state().active_document().unwrap().buffer.text(), PROGRAM);
    // Told in the panel too.
    h.state_mut().run(CommandId::ShowDebugger);
    until(&mut h, "the panel", |h| {
        shows(h, "a > 1 · ≥ 3 · « a = {a} »")
    });
    // Escape changes nothing.
    h.state_mut().run(CommandId::EditBreakpoint);
    until(&mut h, "the card again", |h| shows(h, "Breakpoint, line 1"));
    h.key_press(Key::Escape);
    settle(&mut h, 100);
    assert_eq!(mark(&h).unwrap(), made);
    // And it is taken away there.
    h.state_mut().run(CommandId::EditBreakpoint);
    until(&mut h, "the card once more", |h| {
        shows(h, "Breakpoint, line 1")
    });
    h.get_by_label("Remove").click();
    settle(&mut h, 100);
    assert_eq!(mark(&h), None);
    let _ = std::fs::remove_dir_all(dir);
}

/// A program that ran before its session, left stopped by its debugger: it
/// goes on once the debugger knows the breakpoints, and is let go, not ended.
fn a_program_held_goes_on_and_is_let_go() {
    for scenario in ["held", "held-late"] {
        let (dir, mut h) = project_of(Kind::Gdb, scenario, Duration::from_secs(20));
        let file = std::env::current_exe().unwrap();
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let mut program = std::process::Command::new(&file)
            .arg(fake::RUNNING)
            .spawn()
            .unwrap();
        let pid = program.id().to_string();
        h.state_mut().run(CommandId::AttachDebugger);
        // Before the list is read, there is nothing to choose.
        until(&mut h, "the program in the list", |h| shows(h, &name));
        h.event(Event::Text(pid.clone()));
        settle(&mut h, 100);
        h.key_press(Key::Enter);
        until(&mut h, "the breakpoint", |h| shows(h, "Paused: breakpoint"));
        assert!(shows(&h, &format!("(number {pid})")), "{scenario}");
        h.state_mut().run(CommandId::StopDebugging);
        until(&mut h, "the end", |h| shows(h, "Detached: "));
        vyron_ui::debug::let_go(Duration::from_secs(10));
        let asked = std::fs::read_to_string(dir.join("let-go.txt")).unwrap();
        assert!(asked.contains("\"terminateDebuggee\":false"), "{asked}");
        assert!(program.try_wait().unwrap().is_none(), "it still runs");
        let _ = program.kill();
        let _ = program.wait();
        drop(h);
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Chosen in the list once it was over, a program is said to be: what the
/// debugger then refuses has nothing to do with the rights of the person.
fn a_program_that_ended_since_it_was_listed_is_told() {
    for ends in [true, false] {
        let (dir, mut h) = project_of(Kind::Gdb, "refuse-alone", Duration::from_secs(20));
        let file = std::env::current_exe().unwrap();
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let mut program = std::process::Command::new(&file)
            .arg(fake::RUNNING)
            .spawn()
            .unwrap();
        h.state_mut().run(CommandId::AttachDebugger);
        until(&mut h, "the program in the list", |h| shows(h, &name));
        h.event(Event::Text(program.id().to_string()));
        settle(&mut h, 100);
        if ends {
            program.kill().unwrap();
            program.wait().unwrap();
        }
        h.key_press(Key::Enter);
        until(&mut h, "the end of the session", |h| {
            shows(h, "Debugging session ended.")
        });
        assert_eq!(shows(&h, "This program is over."), ends);
        assert_eq!(shows(&h, "the breakpoints could not be read"), !ends);
        if ends {
            assert!(!shows(&h, "ptrace_scope"));
        }
        let _ = program.kill();
        let _ = program.wait();
        drop(h);
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn main() {
    fake::serve_if_asked();
    let tests: [(&str, fn()); 27] = [
        (
            "a_program_that_ended_since_it_was_listed_is_told",
            a_program_that_ended_since_it_was_listed_is_told,
        ),
        (
            "a_program_held_goes_on_and_is_let_go",
            a_program_held_goes_on_and_is_let_go,
        ),
        (
            "a_debugger_without_conditions_stops_only_when_asked",
            a_debugger_without_conditions_stops_only_when_asked,
        ),
        (
            "the_card_of_a_breakpoint_says_when_it_stops",
            the_card_of_a_breakpoint_says_when_it_stops,
        ),
        (
            "a_debugger_of_go_too_old_to_call_is_told",
            a_debugger_of_go_too_old_to_call_is_told,
        ),
        (
            "the_arguments_shown_are_given_to_a_program_of_go",
            the_arguments_shown_are_given_to_a_program_of_go,
        ),
        ("a_panic_of_go_is_told_whole", a_panic_of_go_is_told_whole),
        (
            "a_go_too_old_for_its_debugger_is_told",
            a_go_too_old_for_its_debugger_is_told,
        ),
        (
            "what_is_asked_while_the_program_starts_is_told_to_gdb",
            what_is_asked_while_the_program_starts_is_told_to_gdb,
        ),
        (
            "the_errors_are_never_asked_of_lldb_while_the_program_runs",
            the_errors_are_never_asked_of_lldb_while_the_program_runs,
        ),
        (
            "what_is_asked_while_the_program_runs_is_told_to_gdb",
            what_is_asked_while_the_program_runs_is_told_to_gdb,
        ),
        (
            "a_program_that_runs_is_not_ended_for_a_missing_answer",
            a_program_that_runs_is_not_ended_for_a_missing_answer,
        ),
        (
            "an_error_that_names_a_signal_is_told_as_it_is",
            an_error_that_names_a_signal_is_told_as_it_is,
        ),
        (
            "an_error_is_told_where_it_is_with_the_arguments_given",
            an_error_is_told_where_it_is_with_the_arguments_given,
        ),
        (
            "what_the_program_wrote_says_its_error",
            what_the_program_wrote_says_its_error,
        ),
        (
            "an_error_without_a_word_is_asked_about",
            an_error_without_a_word_is_asked_about,
        ),
        (
            "an_error_without_a_call_stack_is_told",
            an_error_without_a_call_stack_is_told,
        ),
        (
            "a_debugger_without_filters_is_not_asked_for_them",
            a_debugger_without_filters_is_not_asked_for_them,
        ),
        (
            "a_quote_left_open_does_not_start_the_program",
            a_quote_left_open_does_not_start_the_program,
        ),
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
            "the_reason_that_comes_second_is_told",
            the_reason_that_comes_second_is_told,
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
        match apart::run(test) {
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
