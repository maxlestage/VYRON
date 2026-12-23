//! With a language server that is the test program itself (see `fake`):
//!
//! - one that keeps stopping: its problems go, it starts again three times
//!   in five minutes, then VYRON leaves it, and the editing never stops;
//! - one that keeps its own copy of the documents: whatever the changes,
//!   its copy is the text of the editor, and only what changed is sent;
//! - one that colors the names and gives hints: on a big file, it is asked
//!   about the lines shown only, its answer read whole otherwise;
//! - one that still reads the project when it is asked the symbols: asked
//!   again, they come without a key pressed.
//!
//! This test program is also the server (see `fake`): it runs without the
//! test harness, so that what it writes is only the protocol.

#[path = "../../vyron-lsp/tests/fake/mod.rs"]
mod fake;

use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::Path;
use std::time::{Duration, Instant};
use vyron_core::{CommandId, Language, Locale};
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

fn a_version_of_rust_without_its_server_is_told_and_offered() {
    let (dir, mut h) = mirrored_with("no-component", "no-component", 3);
    until(&mut h, "what is missing", |wb| {
        said(wb).contains("rust-analyzer is not installed for the version of Rust")
    });
    assert!(said(h.state()).contains("1.99.0-nora"));
    // It would only say the same again: started once, not three times more.
    h.run_steps(20);
    std::thread::sleep(Duration::from_millis(300));
    h.run_steps(20);
    assert_eq!(starts(&dir), 1);
    // The banner offers to add it.
    h.get_by_label("Install");
    // VYRON knows when it is there.
    let server = dir.join(format!("fake-lsp{}", std::env::consts::EXE_SUFFIX));
    assert!(!vyron_lsp::starts(&server, &dir));
    std::fs::write(dir.join("fake-lsp-added.txt"), "").unwrap();
    assert!(vyron_lsp::starts(&server, &dir));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project of a big file, with a server that keeps a copy of it.
fn mirrored(name: &str, scenario: &str) -> (std::path::PathBuf, Harness<'static, Workbench>) {
    mirrored_with(name, scenario, 40_000)
}

/// [`mirrored`], with a file of `lines` lines.
fn mirrored_with(
    name: &str,
    scenario: &str,
    lines: usize,
) -> (std::path::PathBuf, Harness<'static, Workbench>) {
    let dir = std::env::temp_dir().join(format!("vyron-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"nora\"\n").unwrap();
    // Two megabytes for 40 000 lines, with characters of two UTF-16 units
    // and of two bytes.
    let mut text = String::new();
    for i in 0..lines {
        text.push_str(&format!("let café_{i} = \"😀 Nora Petit\"; // {i}\n"));
    }
    std::fs::write(dir.join("src/lib.rs"), &text).unwrap();
    std::fs::write(dir.join("fake-lsp.txt"), scenario).unwrap();
    let server = dir.join(format!("fake-lsp{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(std::env::current_exe().unwrap(), &server).unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![dir.join("src/lib.rs")],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    wb.use_language_server(Language::Rust, server);
    let h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    (dir, h)
}

/// Draws until the copy of the server is the text of the editor.
fn same_copy(h: &mut Harness<'static, Workbench>, dir: &Path, what: &str) {
    let copy = dir.join("fake-lsp-mirror.txt");
    until(h, what, |wb| {
        let Some(doc) = wb.active_document() else {
            return false;
        };
        std::fs::read_to_string(&copy).is_ok_and(|c| c == doc.buffer.text())
    });
}

/// The changes the server received, and the bytes of their texts.
fn received(dir: &Path) -> (usize, usize) {
    let text = std::fs::read_to_string(dir.join("fake-lsp-changes.txt")).unwrap_or_default();
    let mut n = text.split_whitespace().map(|n| n.parse().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}

fn only_the_range_changed_is_sent_and_the_copy_of_the_server_is_the_text() {
    let (dir, mut h) = mirrored("ranges", "mirror");
    same_copy(&mut h, &dir, "the document opened");
    let mut steps = 0;
    // The keys are handled, the text is what is expected, and the copy of
    // the server follows.
    let mut check =
        |h: &mut Harness<'static, Workbench>, what: &str, expect: &dyn Fn(&str) -> bool| {
            h.run();
            let text = h.state().active_document().unwrap().buffer.text();
            assert!(
                expect(&text),
                "{what}: {:?}…{:?}",
                &text[..40],
                &text[text.len() - 40..]
            );
            same_copy(h, &dir, what);
            steps += 1;
        };
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("fin".into()));
    check(&mut h, "typing at the end", &|t| {
        t.ends_with("// 39999\nfin")
    });
    h.key_press_modifiers(Modifiers::COMMAND, Key::Home);
    h.event(Event::Text("// début".into()));
    h.key_press(Key::Enter);
    check(&mut h, "typing at the start", &|t| {
        t.starts_with("// début\nlet café_0")
    });
    // After the characters of two units on the line.
    h.key_press(Key::End);
    h.event(Event::Text("é😀".into()));
    check(&mut h, "after the characters of two units", &|t| {
        t.contains("Petit\"; // 0é😀\n")
    });
    h.event(Event::Paste("une\ndeux 😀\ntrois".into()));
    check(&mut h, "pasting lines", &|t| {
        t.contains("// 0é😀une\ndeux 😀\ntrois\nlet")
    });
    h.key_press(Key::Backspace);
    h.key_press(Key::Backspace);
    check(&mut h, "deleting", &|t| t.contains("😀\ntro\nlet"));
    h.key_press(Key::Enter);
    check(&mut h, "a new line", &|t| t.contains("😀\ntro\n\nlet"));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    check(&mut h, "undoing", &|t| !t.contains("\ntro\n\nlet"));
    let (changes, bytes) = received(&dir);
    assert!(changes >= steps, "{changes} changes for {steps} steps");
    // Two megabytes of text, and a few bytes per change.
    assert!(bytes < 200, "{bytes} bytes for {changes} changes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a small file the frames are quick: the completion asked after each
/// key, of a server that offers none, does not send the whole text each
/// time either.
fn whole_texts_go_together_on_a_small_file_too() {
    let (dir, mut h) = mirrored_with("small", "mirror-full", 200);
    same_copy(&mut h, &dir, "the document opened");
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    let (before, _) = received(&dir);
    let start = Instant::now();
    let keys = 40;
    for _ in 0..keys {
        h.event(Event::Text("z".into()));
        h.step();
    }
    let took = start.elapsed();
    h.run();
    same_copy(&mut h, &dir, "the last keys");
    let (changes, _) = received(&dir);
    let changes = changes - before;
    let most = (took.as_millis() / 75) as usize + 2;
    assert!(
        changes <= most.min(keys),
        "{changes} whole texts for {keys} keys in {took:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn whole_texts_go_together_while_typing() {
    let (dir, mut h) = mirrored("whole", "mirror-full");
    same_copy(&mut h, &dir, "the document opened");
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    let start = Instant::now();
    let keys = 40;
    for _ in 0..keys {
        h.event(Event::Text("z".into()));
        h.step();
    }
    let took = start.elapsed();
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    assert!(text.ends_with(&format!("// 39999\n{}", "z".repeat(keys))));
    same_copy(&mut h, &dir, "the last keys");
    let (changes, _) = received(&dir);
    // At most one whole text every 75 ms, and the last one.
    let most = (took.as_millis() / 75) as usize + 2;
    assert!(
        changes <= most.min(keys),
        "{changes} whole texts for {keys} keys in {took:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The questions the server was asked: method, first and last line.
fn asked(dir: &Path) -> Vec<(String, u64, u64)> {
    std::fs::read_to_string(dir.join("fake-lsp-asked.txt"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            Some((
                w.next()?.to_owned(),
                w.next()?.parse().ok()?,
                w.next()?.parse().ok()?,
            ))
        })
        .collect()
}

fn on_a_big_file_the_server_is_asked_about_the_lines_shown_only() {
    let (dir, mut h) = mirrored("colors", "colors");
    // A whole file of two megabytes would come back as gigabytes of colors
    // and hints from a real server: only the lines around those shown.
    until(&mut h, "the colors of the lines shown", |wb| {
        wb.active_document()
            .is_some_and(|d| !d.view.semantic.list.is_empty() && !d.view.inlay.list.is_empty())
    });
    let first = asked(&dir);
    assert!(
        first
            .iter()
            .all(|(m, _, last)| m.ends_with("/range")
                || m == "textDocument/inlayHint" && *last < 1000),
        "{first:?}"
    );
    assert!(
        first
            .iter()
            .any(|(m, _, _)| m == "textDocument/semanticTokens/range")
    );
    let doc = h.state().active_document().unwrap();
    assert_eq!(doc.view.semantic.list[0].line, 0);
    assert!(
        doc.view
            .semantic
            .window
            .as_ref()
            .is_some_and(|w| w.end < 1000)
    );

    // At the end of the file: asked again, about the last lines.
    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    until(&mut h, "the colors of the last lines", |wb| {
        wb.active_document().is_some_and(|d| {
            d.view
                .semantic
                .list
                .first()
                .is_some_and(|t| t.line > 39_000)
                && d.view.inlay.list.first().is_some_and(|t| t.line > 39_000)
        })
    });
    let all = asked(&dir);
    assert!(
        all.iter()
            .all(|(m, _, _)| m != "textDocument/semanticTokens/full"),
        "{all:?}"
    );

    // A small file: all of it at once, as before.
    std::fs::write(dir.join("src/small.rs"), "fn small() {}\n").unwrap();
    h.state_mut().open_path(dir.join("src/small.rs"));
    until(&mut h, "the colors of the small file", |_| {
        asked(&dir)
            .iter()
            .any(|(m, _, _)| m == "textDocument/semanticTokens/full")
    });
    let _ = std::fs::remove_dir_all(&dir);
}

fn a_word_with_nothing_to_say_is_asked_about_once_while_the_pointer_rests() {
    let (dir, mut h) = mirrored("hover", "colors");
    until(&mut h, "the server ready", |wb| {
        wb.active_document()
            .is_some_and(|d| !d.view.semantic.list.is_empty())
    });
    let hovers = |dir: &Path| {
        asked(dir)
            .iter()
            .filter(|(m, _, _)| m == "textDocument/hover")
            .count()
    };
    // The pointer rests on the text: the server, asked, has nothing to say.
    // Along a line until the pointer is on its text.
    let mut x = 100.0;
    while hovers(&dir) == 0 {
        assert!(x < 1200.0, "no word under the pointer");
        h.event(Event::PointerMoved(egui::pos2(x, 160.0)));
        for _ in 0..4 {
            h.run();
            std::thread::sleep(Duration::from_millis(20));
        }
        x += 40.0;
    }
    assert_eq!(hovers(&dir), 1);
    // It stays there: the server is not asked again and again, and the
    // interface does not keep drawing.
    for _ in 0..60 {
        h.run();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(hovers(&dir), 1);
    // On another word: asked about it.
    h.event(Event::PointerMoved(egui::pos2(x - 40.0, 240.0)));
    until(&mut h, "the server asked about the other word", |_| {
        hovers(&dir) == 2
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// A server that takes its time: what was asked before it was ready, or
/// before it had read the project, or before it answered, is not lost.
fn a_slow_server_is_awaited() {
    let dir = std::env::temp_dir().join(format!("vyron-ui-slow-lsp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"nora\"\n").unwrap();
    std::fs::write(dir.join("src/lib.rs"), "fn nora() {}\n").unwrap();
    std::fs::write(dir.join("fake-lsp.txt"), "slow").unwrap();
    let server = dir.join(format!("fake-lsp{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(std::env::current_exe().unwrap(), &server).unwrap();
    let mut wb = Workbench::new(Options {
        folder: Some(dir.clone()),
        files: vec![dir.join("src/lib.rs")],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    wb.use_language_server(Language::Rust, server);
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);

    // The caret rests on a name while the server starts: its places come
    // once it is ready.
    until(&mut h, "the places of the name", |wb| {
        !wb.active_document()
            .unwrap()
            .view
            .symbol_marks
            .list
            .is_empty()
    });

    // Enter before the actions came: they are awaited, then chosen.
    h.state_mut().run(CommandId::CodeAction);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().palette_is_open(), "the palette closed empty");
    let text = |wb: &Workbench| wb.active_document().unwrap().buffer.text();
    let start = Instant::now();
    while !text(h.state()).starts_with("// fixed") {
        assert!(start.elapsed() < Duration::from_secs(20), "no action");
        h.run();
        if h.state().palette_is_open() && h.query_by_label("Mark as fixed").is_some() {
            h.key_press(Key::Enter);
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    // A name of the project asked while the server reads it: asked again
    // until it is found.
    h.state_mut().run(CommandId::GoToSymbolInProject);
    h.run();
    h.event(Event::Text("Baske".into()));
    let start = Instant::now();
    while h.query_by_label("Basket").is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "no symbol came");
        h.run();
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A lens the server could not resolve yet (it was reading the project):
/// asked again, it comes with its title, not left without one.
fn a_lens_not_resolved_yet_is_asked_again() {
    let (dir, mut h) = mirrored_with("lens", "lens", 3);
    until(&mut h, "the lens resolved", |wb| {
        wb.active_document().is_some_and(|d| {
            d.view.lens.list.iter().any(|l| {
                l.command
                    .as_ref()
                    .is_some_and(|c| c.title == "3 references")
            })
        })
    });
    h.run();
    h.get_by_label("3 references");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The symbols of a file, asked while the server still reads the project:
/// refused, then none. The breadcrumbs end with the symbol of the caret all
/// the same, without waiting for the next change of the text.
fn the_symbol_of_the_caret_comes_once_the_server_has_read_the_project() {
    let (dir, mut h) = mirrored_with("preparing", "preparing", 3);
    let start = Instant::now();
    while h.query_by_label("nora").is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "no symbol");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(h.state().active_document().unwrap().buffer.version(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

fn main() {
    fake::serve_if_asked();
    let tests: [(&str, fn()); 10] = [
        (
            "a_version_of_rust_without_its_server_is_told_and_offered",
            a_version_of_rust_without_its_server_is_told_and_offered,
        ),
        ("a_slow_server_is_awaited", a_slow_server_is_awaited),
        (
            "a_server_that_keeps_stopping_is_started_again_three_times_then_left",
            a_server_that_keeps_stopping_is_started_again_three_times_then_left,
        ),
        (
            "only_the_range_changed_is_sent_and_the_copy_of_the_server_is_the_text",
            only_the_range_changed_is_sent_and_the_copy_of_the_server_is_the_text,
        ),
        (
            "whole_texts_go_together_while_typing",
            whole_texts_go_together_while_typing,
        ),
        (
            "whole_texts_go_together_on_a_small_file_too",
            whole_texts_go_together_on_a_small_file_too,
        ),
        (
            "on_a_big_file_the_server_is_asked_about_the_lines_shown_only",
            on_a_big_file_the_server_is_asked_about_the_lines_shown_only,
        ),
        (
            "a_word_with_nothing_to_say_is_asked_about_once_while_the_pointer_rests",
            a_word_with_nothing_to_say_is_asked_about_once_while_the_pointer_rests,
        ),
        (
            "a_lens_not_resolved_yet_is_asked_again",
            a_lens_not_resolved_yet_is_asked_again,
        ),
        (
            "the_symbol_of_the_caret_comes_once_the_server_has_read_the_project",
            the_symbol_of_the_caret_comes_once_the_server_has_read_the_project,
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
