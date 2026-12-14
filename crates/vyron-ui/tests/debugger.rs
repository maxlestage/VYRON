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
    let mut wb = Workbench::new(Options {
        folder: Some(dir.to_path_buf()),
        files: vec![dir.join("count.c")],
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
        .filter_map(|n| n.accesskit_node().label())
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
