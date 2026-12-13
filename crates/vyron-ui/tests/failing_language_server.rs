//! A language server that keeps stopping: its problems go, it starts
//! again three times in five minutes, then VYRON leaves it, and the
//! editing never stops.
//!
//! This test program is also the server (see `fake`): it runs without the
//! test harness, so that what it writes is only the protocol.

#[path = "../../vyron-lsp/tests/fake/mod.rs"]
mod fake;

use egui::{Event, vec2};
use egui_kittest::Harness;
use std::path::Path;
use std::time::{Duration, Instant};
use vyron_core::{Language, Locale};
use vyron_ui::{Options, Workbench};

/// Draws until `done`, for at most twenty seconds.
fn until(h: &mut Harness<'static, Workbench>, what: &str, done: impl Fn(&Workbench) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "waited too long: {what}"
        );
        h.run();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn said(wb: &Workbench) -> String {
    wb.message().map(|m| m.text.clone()).unwrap_or_default()
}

fn starts(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("fake-lsp-starts.txt"))
        .map(|s| s.lines().count())
        .unwrap_or(0)
}

fn a_server_that_keeps_stopping_is_started_again_three_times_then_left() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-failing-lsp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"nora\"\n").unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(dir.join("fake-lsp.txt"), "crash-on-change").unwrap();
    let server = dir.join(format!("fake-lsp{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(std::env::current_exe().unwrap(), &server).unwrap();

    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![dir.join("src/main.rs")],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    wb.use_language_server(Language::Rust, server);
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    until(&mut h, "the problem of the server", |wb| {
        wb.problem_counts().0 == 1
    });
    assert_eq!(starts(&dir), 1);

    // Each change stops the server: its problem goes, and it starts again.
    for n in 1..=3 {
        h.event(Event::Text("x".into()));
        until(&mut h, "the server starts again", |wb| {
            said(wb).contains(&format!("starts again ({n}/3)"))
        });
        assert!(
            said(h.state()).contains("crashed on a change"),
            "{}",
            said(h.state())
        );
        until(&mut h, "the problem again", |wb| wb.problem_counts().0 == 1);
        assert_eq!(starts(&dir), n + 1);
    }

    // The fourth time in five minutes: it is left stopped, without problems.
    h.event(Event::Text("x".into()));
    until(&mut h, "the server is left", |wb| {
        said(wb).contains("already 3 restarts")
    });
    for _ in 0..20 {
        h.run();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(h.state().problem_counts(), (0, 0));
    assert_eq!(starts(&dir), 4);

    // The editing went on all along.
    h.event(Event::Text("y".into()));
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(text, "xxxxyfn main() {}\n");
    let _ = std::fs::remove_dir_all(&dir);
}

fn main() {
    fake::serve_if_asked();
    let start = Instant::now();
    a_server_that_keeps_stopping_is_started_again_three_times_then_left();
    println!(
        "test a_server_that_keeps_stopping_is_started_again_three_times_then_left ... ok ({:.1} s)",
        start.elapsed().as_secs_f32()
    );
    println!("test result: ok. 1 passed; 0 failed; 0 ignored");
}
