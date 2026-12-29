//! With a language server that is the test program itself (see `fake`):
//!
//! - one that keeps stopping: its problems go, it starts again three times
//!   in five minutes, then VYRON leaves it, and the editing never stops;
//! - one that keeps its own copy of the documents: whatever the changes,
//!   its copy is the text of the editor, and only what changed is sent;
//! - one that colors the names and gives hints: on a big file, it is asked
//!   about the lines shown only, its answer read whole otherwise;
//! - one that still reads the project when it is asked the symbols: asked
//!   again, they come without a key pressed;
//! - one that changes the files of the project: what it wrote is told, and
//!   what it could not write is said;
//! - one that answers late, or about an old text: what it wants to change is
//!   put in the text it is for, or nowhere.
//!
//! This test program is also the server (see `fake`): it runs without the
//! test harness, so that what it writes is only the protocol.

mod apart;
#[path = "../../vyron-lsp/tests/fake/mod.rs"]
mod fake;

use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use vyron_core::i18n::{EN, fill};
use vyron_core::{CommandId, Language, Locale};
use vyron_filesystem::By;
use vyron_settings::Paths;
use vyron_ui::{Options, Workbench};

/// Draws until `done`, for at most twenty seconds.
fn until(h: &mut Harness<'static, Workbench>, what: &str, done: impl Fn(&Workbench) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "waited too long: {what}; the window says {:?}; in front, {:?}",
            said(h.state()),
            h.state().active_document().map(|d| d.buffer.text())
        );
        h.run();
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits for the file given when the window opens: it is read on a thread,
/// later than the first image on a slow computer.
fn opened(h: &mut Harness<'static, Workbench>) {
    until(h, "the file", |wb| wb.active_document().is_some());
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
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    opened(&mut h);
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

    opened(&mut h);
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
    let text = |wb: &Workbench| wb.active_document().unwrap().buffer.text();
    // On a slow computer, the actions may be there before the key.
    assert!(
        h.state().palette_is_open() || text(h.state()).starts_with("// fixed"),
        "the palette closed empty"
    );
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

/// A server that reads a project for long refuses several lenses each time:
/// that is one try, not several, and the titles come in the end.
fn a_server_long_busy_still_gives_its_lenses() {
    let (dir, mut h) = mirrored_with("lens-busy", "lens-busy", 3);
    let titles = |wb: &Workbench| {
        let lenses = wb.active_document().map(|d| d.view.lens.list.clone());
        let lenses = lenses.unwrap_or_default();
        let named = |l: &&vyron_lsp::proto::CodeLens| l.command.is_some();
        lenses.iter().filter(named).count()
    };
    until(&mut h, "the three lenses", |wb| titles(wb) == 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A server says that it knows more, then refuses the question that follows:
/// it is asked again, without the text having to change.
fn a_server_that_refuses_after_saying_it_knows_more_is_asked_again() {
    let (dir, mut h) = mirrored_with("knows-more", "knows-more", 3);
    until(&mut h, "the lens, the colour and the hint", |wb| {
        wb.active_document().is_some_and(|d| {
            let lens = d.view.lens.of_line(0).next().is_some();
            lens && !d.view.semantic.list.is_empty() && !d.view.inlay.list.is_empty()
        })
    });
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
    assert_eq!(
        h.state().active_document().unwrap().buffer.version(),
        Default::default()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project of Rust with these files in `src`, the first one open, and a
/// server; `shop`, in a folder where VYRON keeps its own files too. The
/// person protected the files `held`.
fn shop(
    name: &str,
    scenario: &str,
    files: &[(&str, &str)],
    held: &[&str],
) -> (PathBuf, Harness<'static, Workbench>) {
    // A place of its own each time: Windows keeps the server of the one before
    // until it has ended.
    static MADE: AtomicUsize = AtomicUsize::new(0);
    let nth = MADE.fetch_add(1, Ordering::Relaxed);
    let name = format!("vyron-ui-{name}-{}-{nth}", std::process::id());
    let place = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&place);
    let dir = place.join("shop");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"nora\"\n").unwrap();
    for (name, text) in files {
        let path = dir.join("src").join(name);
        std::fs::write(&path, text).unwrap();
        protect(&path, held.contains(name));
    }
    std::fs::write(dir.join("fake-lsp.txt"), scenario).unwrap();
    let server = dir.join(format!("fake-lsp{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(std::env::current_exe().unwrap(), &server).unwrap();
    let data = place.join("data");
    let mut wb = Workbench::new(Options {
        paths: Some(Paths::under(&data, &data)),
        folder: Some(dir.clone()),
        files: vec![dir.join("src").join(files[0].0)],
        ..Options::default()
    });
    wb.change_settings(|s| s.appearance.locale = Some(Locale::En));
    wb.use_language_server(Language::Rust, server);
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    opened(&mut h);
    (dir, h)
}

/// Protects a file, as the person does, or lets it be written again.
fn protect(path: &Path, readonly: bool) {
    let mut held = path.metadata().unwrap().permissions();
    held.set_readonly(readonly);
    std::fs::set_permissions(path, held).unwrap();
}

/// What was told of the files of `src`, by their names.
fn told(wb: &Workbench, dir: &Path) -> Vec<(By, Vec<String>)> {
    let name = |c: &vyron_filesystem::Change| {
        let path = c.path.strip_prefix(dir.join("src")).unwrap_or(&c.path);
        path.display().to_string()
    };
    let all = wb.files_told();
    let told = all.iter().map(|changes| {
        let mut names: Vec<String> = changes.files.iter().map(name).collect();
        names.sort();
        (changes.by, names)
    });
    told.collect()
}

/// Waits for a server to hear of files written on the disk, once each.
fn hears_of(h: &mut Harness<'static, Workbench>, dir: &Path, names: &[&str]) {
    let heard = dir.join("fake-lsp-watched.txt");
    let read = || std::fs::read_to_string(&heard).unwrap_or_default();
    until(h, "the files written", |_| {
        names.iter().all(|name| read().contains(name))
    });
    let mut lines: Vec<String> = read().lines().map(str::to_owned).collect();
    assert_eq!(lines.remove(0), "told");
    lines.sort();
    let expected: Vec<String> = names.iter().map(|name| format!("2 {name}")).collect();
    assert_eq!(lines, expected);
}

/// A name changed in the whole project: only what was written is counted and
/// told, in one announcement, and the file left alone is named.
fn a_name_changed_everywhere_is_told_with_what_was_left() {
    let files = [
        ("a.rs", "fn cart() {}\n"),
        ("b.rs", "// one\r\ncart();\r\n// two\n"),
        ("c.rs", "cart();\ncart();\n"),
        ("d.rs", "cart();\n"),
    ];
    let (dir, mut h) = shop("renames", "rename", &files, &["d.rs"]);
    let at = |name: &str| dir.join("src").join(name);
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(4, false);
    let start = Instant::now();
    while h.query_by_label(EN.lsp_rename_title).is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "not ready");
        std::thread::sleep(Duration::from_millis(20));
        h.state_mut().run(CommandId::RenameSymbol);
        h.run();
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("basket".into()));
    h.run();
    h.key_press(Key::Enter);
    until(&mut h, "the new name", |wb| {
        let changed = wb.active_document().unwrap().buffer.text();
        // The files that are not open are written on a thread.
        changed.contains("basket") && !wb.files_told().is_empty()
    });
    h.run();
    protect(&at("d.rs"), false);
    let read = |name: &str| std::fs::read_to_string(at(name)).unwrap();
    // Each line ends as it did.
    assert_eq!(read("b.rs"), "// one\r\nbasket();\r\n// two\n");
    assert_eq!(read("c.rs"), "basket();\nbasket();\n");
    assert_eq!(read("d.rs"), "cart();\n");
    let written = vec!["b.rs".to_owned(), "c.rs".to_owned()];
    assert_eq!(told(h.state(), &dir), [(By::Tool, written)]);
    hears_of(&mut h, &dir, &["b.rs", "c.rs"]);
    let text = said(h.state());
    let left = Path::new("src").join("d.rs");
    assert!(text.contains(&format!("{}: ", left.display())), "{text}");
    assert!(text.contains(&EN.plain("the file is read-only")), "{text}");
    assert!(text.contains(&fill(EN.lsp_renamed, &[&4, &3])), "{text}");
    let history = dir.with_file_name("data");
    let history = Paths::under(&history, &history).history;
    let kept = vyron_filesystem::history::versions(&history, &at("c.rs"));
    let kept: Vec<String> = kept.iter().map(|v| v.text().unwrap()).collect();
    assert_eq!(kept, ["cart();\ncart();\n", "basket();\nbasket();\n"]);
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// A server that asks to change files is told the truth.
fn a_server_is_told_whether_its_changes_were_made() {
    for protected in [false, true] {
        let files = [("a.rs", "// a\n"), ("b.rs", "// b\n"), ("c.rs", "// c\n")];
        let held: &[&str] = if protected { &["b.rs"] } else { &[] };
        let (dir, mut h) = shop("applies", "apply", &files, held);
        let at = |name: &str| dir.join("src").join(name);
        let answer = dir.join("fake-lsp-applied.txt");
        until(&mut h, "the answer", |_| {
            std::fs::read_to_string(&answer).is_ok_and(|text| text.ends_with('}'))
        });
        h.run();
        protect(&at("b.rs"), false);
        let answer = std::fs::read_to_string(&answer).unwrap();
        let applied = format!("\"applied\":{}", !protected);
        assert!(answer.contains(&applied), "{answer}");
        assert_eq!(answer.contains("b.rs"), protected, "{answer}");
        let read = |name: &str| std::fs::read_to_string(at(name)).unwrap();
        assert_eq!(read("c.rs"), "// served\n// c\n");
        assert_eq!(read("b.rs") == "// b\n", protected);
        let written: &[&str] = match protected {
            true => &["c.rs"],
            false => &["b.rs", "c.rs"],
        };
        let names = written.iter().map(|name| name.to_string()).collect();
        assert_eq!(told(h.state(), &dir), [(By::Tool, names)]);
        hears_of(&mut h, &dir, written);
        assert_eq!(said(h.state()).contains("b.rs"), protected);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// What a server changes, asked by the person.
const ASKED: [&str; 5] = ["symbol", "imports", "action", "format", "file"];

/// The project of [`ask`]: `a.rs` and `c.rs` are open, `b.rs` and `d.rs` are not.
const CARTS: [(&str, &str); 4] = [
    ("a.rs", "fn cart() {}\n"),
    ("b.rs", "cart();\n"),
    ("c.rs", "mod cart;\nmod b;\n"),
    ("d.rs", "mod b;\n"),
];

/// Opens `CARTS`, with the caret on a name, and asks for a change: the server
/// waits for `fake-lsp-go.txt` before it answers.
fn ask(what: &str, name: &str, scenario: &str) -> (PathBuf, Harness<'static, Workbench>) {
    let (dir, mut h) = shop(name, scenario, &CARTS, &[]);
    h.state_mut().open_path(dir.join("src/c.rs"));
    h.run();
    h.state_mut().open_path(dir.join("src/a.rs"));
    h.run();
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_caret(4, false);
    // Not ready yet, nothing is asked.
    let start = Instant::now();
    while h.query_by_label(EN.lsp_rename_title).is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "not ready");
        std::thread::sleep(Duration::from_millis(20));
        h.state_mut().run(CommandId::RenameSymbol);
        h.run();
    }
    if what == "symbol" {
        h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        h.event(Event::Text("basket".into()));
        h.run();
        h.key_press(Key::Enter);
        h.run();
        return (dir, h);
    }
    h.key_press(Key::Escape);
    h.run();
    match what {
        "imports" => h.state_mut().run(CommandId::OrganizeImports),
        "format" => h.state_mut().run(CommandId::FormatDocument),
        "action" => {
            h.state_mut().run(CommandId::CodeAction);
            let start = Instant::now();
            while h.query_by_label("Mark as fixed").is_none() {
                assert!(start.elapsed() < Duration::from_secs(20), "no action");
                h.run();
                std::thread::sleep(Duration::from_millis(20));
            }
            h.key_press(Key::Enter);
        }
        _ => {
            h.get_by_label("b.rs").click_secondary();
            h.run();
            h.get_by_label(EN.ex_rename).click();
            h.run();
            h.key_press_modifiers(Modifiers::COMMAND, Key::A);
            h.event(Event::Text("menu.rs".into()));
            h.run();
            h.key_press(Key::Enter);
        }
    }
    h.run();
    (dir, h)
}

/// The text of an open document, by the name of its file.
fn text_of(wb: &Workbench, name: &str) -> String {
    let doc = wb.documents().iter().find(|d| d.title() == name);
    doc.unwrap().buffer.text()
}

/// A line typed while the server works: its places are those of the text
/// before. Nothing is written anywhere, and the person knows, whether the
/// server answers, says itself that the text changed, or answers nothing.
fn an_answer_about_a_text_that_changed_changes_nothing() {
    let both =
        ["held", "held-changed", "held-nothing"].map(|scenario| ASKED.map(|what| (what, scenario)));
    for (what, scenario) in both.into_iter().flatten() {
        let (dir, mut h) = ask(what, "late", scenario);
        // For a file renamed, the text that names it.
        let typed = if what == "file" { "c.rs" } else { "a.rs" };
        h.state_mut().open_path(dir.join("src").join(typed));
        h.run();
        let doc = h.state_mut().active_document_mut().unwrap();
        doc.buffer.set_caret(0, false);
        h.event(Event::Text("// mine".into()));
        h.key_press(Key::Enter);
        h.run();
        std::fs::write(dir.join("fake-lsp-go.txt"), "").unwrap();
        let asked = format!("{what}, {scenario}");
        until(&mut h, &asked, |wb| said(wb) == EN.ai_edit_changed);
        h.run();
        for (name, text) in CARTS {
            let on_disk = std::fs::read_to_string(dir.join("src").join(name)).unwrap();
            assert_eq!(on_disk, text, "{what}: {name}");
        }
        for name in ["a.rs", "c.rs"] {
            let text = CARTS.iter().find(|(n, _)| *n == name).unwrap().1;
            let mine = if name == typed { "// mine\n" } else { "" };
            assert_eq!(text_of(h.state(), name), format!("{mine}{text}"), "{what}");
        }
        std::thread::sleep(Duration::from_millis(100));
        assert!(!dir.join("fake-lsp-ran.txt").exists(), "{what}");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// The same answers, on the text they are for.
fn a_late_answer_changes_the_text_it_is_for() {
    for what in ASKED {
        let (dir, mut h) = ask(what, "in-time", "held");
        let ran = dir.join("fake-lsp-ran.txt");
        std::fs::write(dir.join("fake-lsp-go.txt"), "").unwrap();
        let (name, expected) = match what {
            "symbol" => ("a.rs", "fn basket() {}\n"),
            "format" => ("a.rs", "// formatted\nfn cart() {}\n"),
            "file" => ("c.rs", "mod cart;\nmod menu;\n"),
            _ => ("a.rs", "// fixed\nfn cart() {}\n"),
        };
        until(&mut h, what, |wb| text_of(wb, name) == expected);
        // The files that are not open, and the command, come after.
        let read = |name: &str| std::fs::read_to_string(dir.join("src").join(name));
        until(&mut h, what, |_| match what {
            "symbol" => read("b.rs").is_ok_and(|text| text == "basket();\n"),
            "file" => {
                read("menu.rs").is_ok() && read("d.rs").is_ok_and(|text| text == "mod menu;\n")
            }
            "format" => true,
            _ => ran.exists(),
        });
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}

/// The list of actions is for the text it was asked on: chosen after the text
/// changed, none is done, and the server is asked nothing.
fn an_action_of_an_old_list_is_not_done() {
    let (dir, mut h) = shop("list", "held", &CARTS, &[]);
    let start = Instant::now();
    while h.query_by_label("Mark as fixed").is_none() {
        assert!(start.elapsed() < Duration::from_secs(20), "no action");
        if !h.state().palette_is_open() {
            h.state_mut().run(CommandId::CodeAction);
        }
        h.run();
        std::thread::sleep(Duration::from_millis(20));
    }
    let doc = h.state_mut().active_document_mut().unwrap();
    doc.buffer.set_text("// mine\n");
    h.key_press(Key::Enter);
    std::fs::write(dir.join("fake-lsp-go.txt"), "").unwrap();
    until(&mut h, "the refusal", |wb| said(wb) == EN.ai_edit_changed);
    assert_eq!(text_of(h.state(), "a.rs"), "// mine\n");
    assert!(dir.join("fake-lsp-go.txt").exists());
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// The answers of the editor to the changes a server asked for itself.
fn applied(dir: &Path) -> Vec<bool> {
    let text = std::fs::read_to_string(dir.join("fake-lsp-applied.txt")).unwrap_or_default();
    let whole = text.lines().filter(|line| line.ends_with('}'));
    whole
        .map(|line| line.contains("\"applied\":true"))
        .collect()
}

/// A server asks for changes in a text that is not the last one: it hears
/// that they were not made.
fn changes_a_server_wants_in_an_old_text_are_refused() {
    let (dir, mut h) = shop("old", "apply-old", &[("a.rs", "// a\n")], &[]);
    // Typed until the server is there, and hears of a change.
    let start = Instant::now();
    while applied(&dir).is_empty() {
        assert!(start.elapsed() < Duration::from_secs(20), "no answer");
        h.event(Event::Text("x".into()));
        for _ in 0..5 {
            h.run();
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    assert_eq!(applied(&dir), [false]);
    let text = text_of(h.state(), "a.rs");
    assert_eq!(text.trim_start_matches('x'), "// a\n");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

/// Two changes, the second one as soon as the first is answered: the server
/// has the new text before the answer, and both are made.
fn changes_a_server_wants_one_after_another_are_made() {
    let (dir, mut h) = shop("twice", "apply-twice", &[("a.rs", "// a\n")], &[]);
    until(&mut h, "both answers", |_| applied(&dir).len() == 2);
    assert_eq!(applied(&dir), [true, true]);
    assert_eq!(text_of(h.state(), "a.rs"), "// two\n// one\n// a\n");
    let _ = std::fs::remove_dir_all(dir.parent().unwrap());
}

fn main() {
    fake::serve_if_asked();
    let tests: [(&str, fn()); 19] = [
        (
            "an_answer_about_a_text_that_changed_changes_nothing",
            an_answer_about_a_text_that_changed_changes_nothing,
        ),
        (
            "a_late_answer_changes_the_text_it_is_for",
            a_late_answer_changes_the_text_it_is_for,
        ),
        (
            "an_action_of_an_old_list_is_not_done",
            an_action_of_an_old_list_is_not_done,
        ),
        (
            "changes_a_server_wants_in_an_old_text_are_refused",
            changes_a_server_wants_in_an_old_text_are_refused,
        ),
        (
            "changes_a_server_wants_one_after_another_are_made",
            changes_a_server_wants_one_after_another_are_made,
        ),
        (
            "a_name_changed_everywhere_is_told_with_what_was_left",
            a_name_changed_everywhere_is_told_with_what_was_left,
        ),
        (
            "a_server_is_told_whether_its_changes_were_made",
            a_server_is_told_whether_its_changes_were_made,
        ),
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
            "a_server_long_busy_still_gives_its_lenses",
            a_server_long_busy_still_gives_its_lenses,
        ),
        (
            "a_server_that_refuses_after_saying_it_knows_more_is_asked_again",
            a_server_that_refuses_after_saying_it_knows_more_is_asked_again,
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
