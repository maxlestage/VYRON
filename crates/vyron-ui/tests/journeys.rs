//! Whole journeys through VYRON, as a person makes them, from the opening
//! of a project to what is left on the disk:
//!
//! - open a project, go to a file, search the project and go to a result;
//! - rename a name everywhere it is used, then save;
//! - debug up to a breakpoint, look at the values, go on to the next one
//!   and to the end;
//! - change a file, save it and commit it with Git;
//! - quit, and find the project, the tabs and the caret at the next launch;
//! - work for a long time, or be killed at any moment (see [`long`]).
//!
//! The language server and the debugger are this test program itself (see
//! the `fake` modules): it runs without the test harness, so that what it
//! writes, when it is one of them, is only the protocol.

/// A test and its name, for the list in `main`.
macro_rules! tests {
    ($($name:ident),* $(,)?) => { [$((stringify!($name), $name as fn())),*] };
}

mod apart;
#[path = "../../vyron-dap/tests/fake/mod.rs"]
mod fake_dap;
#[path = "../../vyron-lsp/tests/fake/mod.rs"]
mod fake_lsp;
mod long;

use long::{a_long_day_leaves_nothing_behind, killed_at_any_moment_it_finds_its_work};

use egui::{Event, Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vyron_core::{CommandId, Language, Locale};
use vyron_settings::Paths;
use vyron_ui::{Dialogs, Options, Workbench};

const MAIN: &str = "mod basket;\n\nfn main() {\n    let mut basket = basket::Basket::new();\n    basket.add(3);\n    basket.add(4);\n    println!(\"{}\", basket.total());\n}\n";

const BASKET: &str = "pub struct Basket {\n    items: Vec<u32>,\n}\n\nimpl Basket {\n    pub fn new() -> Basket {\n        Basket { items: Vec::new() }\n    }\n\n    pub fn add(&mut self, n: u32) {\n        self.items.push(n);\n    }\n\n    pub fn total(&self) -> u32 {\n        self.items.iter().sum()\n    }\n}\n";

/// Dialogs that give prepared answers.
struct Scripted(VecDeque<PathBuf>);

impl Dialogs for Scripted {
    fn open_file(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        self.0.pop_front()
    }
    fn open_folder(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        self.0.pop_front()
    }
    fn save_file(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
        self.0.pop_front()
    }
}

/// A project of Nora's: a basket that adds up what is put in it.
fn project(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyron-journey-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let dir = std::fs::canonicalize(&dir).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"basket\"\nversion = \"0.1.0\"\nauthors = [\"Nora Petit <nora@example.com>\"]\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), MAIN).unwrap();
    std::fs::write(dir.join("src/basket.rs"), BASKET).unwrap();
    dir
}

/// VYRON, its settings and its memory in `config`, the dialogs answering
/// `answers`.
fn launch(
    config: &Path,
    answers: Vec<PathBuf>,
    prepare: impl FnOnce(&mut Workbench),
) -> Harness<'static, Workbench> {
    let mut wb = Workbench::new(Options {
        paths: Some(Paths::under(config, config)),
        dialogs: Box::new(Scripted(answers.into())),
        ..Options::default()
    });
    wb.change_settings(|s| {
        s.appearance.locale = Some(Locale::En);
        s.editor.cursor_blink = false;
    });
    prepare(&mut wb);
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    h.run();
    h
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
            "waited too long: {what} ({:?})",
            said(h)
        );
        h.state_mut().poll();
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    h.run();
}

/// Draws for a while.
fn settle(h: &mut Harness<'static, Workbench>, millis: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(millis) {
        h.state_mut().poll();
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    h.run();
}

fn shows(h: &Harness<'static, Workbench>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

fn said(h: &Harness<'static, Workbench>) -> String {
    h.state()
        .message()
        .map(|m| m.text.clone())
        .unwrap_or_default()
}

fn active(h: &Harness<'static, Workbench>) -> Option<PathBuf> {
    h.state().active_document().and_then(|d| d.path.clone())
}

fn caret(h: &Harness<'static, Workbench>) -> (usize, usize) {
    h.state().active_document().unwrap().buffer.caret_position()
}

fn text(h: &Harness<'static, Workbench>) -> String {
    h.state().active_document().unwrap().buffer.text()
}

/// Puts the caret at `line:column` (from 1), as Go to Line does.
fn go_to(h: &mut Harness<'static, Workbench>, place: &str) {
    h.key_press_modifiers(Modifiers::CTRL, Key::G);
    h.run();
    h.event(Event::Text(place.into()));
    h.run();
    h.key_press(Key::Enter);
    h.run();
}

/// Types `what` in the field or the editor that has the focus.
fn type_text(h: &mut Harness<'static, Workbench>, what: &str) {
    h.event(Event::Text(what.into()));
    h.run();
}

/// Copies this test program into `dir` under `name`: the server or the
/// debugger of the journey.
fn fake_in(dir: &Path, name: &str) -> PathBuf {
    let program = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    // Close to a gigabyte: another name for it, where the disk can.
    let me = std::env::current_exe().unwrap();
    if std::fs::hard_link(&me, &program).is_err() {
        std::fs::copy(&me, &program).unwrap();
    }
    program
}

/// Opens a project from the welcome screen, goes to a file by its name,
/// searches a word in the whole project and goes to one of the places.
fn open_a_project_and_search_it() {
    let dir = project("search");
    let config = dir.with_extension("config");
    let mut h = launch(&config, vec![dir.clone()], |wb| {
        wb.use_no_language_server(Language::Rust)
    });
    assert!(shows(&h, "Open Folder"), "the welcome screen");

    // Open Folder, the dialog answers the project.
    h.state_mut().run(CommandId::OpenFolder);
    until(&mut h, "the files of the project", |h| {
        h.state().tree().is_some_and(|t| t.root() == dir) && shows(h, "src")
    });
    assert!(
        h.state().title().contains("vyron-journey-search"),
        "{}",
        h.state().title()
    );
    // A project out of Git: the status bar says so, it names no branch.
    until(&mut h, "Git read", |h| !h.state().is_busy());
    assert!(shows(&h, "No Git repository"), "the status bar");
    assert!(!shows(&h, "HEAD"), "a branch of no repository");

    // Go to File: a few letters of the name, and Enter.
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.run();
    type_text(&mut h, "bask");
    until(&mut h, "basket.rs found", |h| shows(h, "basket.rs"));
    h.key_press(Key::Enter);
    until(&mut h, "basket.rs open", |h| {
        active(h) == Some(dir.join("src/basket.rs"))
    });

    // Search the project: every place of `total`, in both files.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
    h.run();
    type_text(&mut h, "total");
    until(&mut h, "the results", |h| shows(h, "2 results in 2 files"));

    // The place in main.rs: the file opens, the caret on the word.
    h.get_by_label_contains("main.rs (1)");
    h.get_by_label("7: println!(\"{}\", basket.total());")
        .click();
    until(&mut h, "main.rs open at the place", |h| {
        active(h) == Some(dir.join("src/main.rs"))
    });
    assert_eq!(caret(&h).0, 6, "the line of `basket.total()`");
    let _ = std::fs::remove_dir_all(&config);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Renames a type with the language server: every file that uses it
/// changes, the open one in the editor, the other too; then all is saved.
fn rename_a_name_everywhere() {
    let dir = project("rename");
    let config = dir.with_extension("config");
    std::fs::write(dir.join("fake-lsp.txt"), "rename").unwrap();
    let server = fake_in(&dir, "fake-lsp");
    let mut h = launch(&config, vec![], |wb| {
        wb.use_language_server(Language::Rust, server)
    });
    h.state_mut().open_folder(dir.clone());
    h.state_mut().open_path(dir.join("src/main.rs"));
    settle(&mut h, 100);

    // On `Basket` of `basket::Basket::new()`, at once: F2, the new name.
    go_to(&mut h, "4:32");
    h.key_press(Key::F2);
    // Pressed again if the server was not there yet.
    until(&mut h, "the field of the new name", |h| {
        if !shows(h, "New name") {
            h.key_press(Key::F2);
        }
        shows(h, "New name")
    });
    type_text(&mut h, "Cart");
    h.key_press(Key::Enter);
    until(&mut h, "the renaming", |h| said(h).contains("Renamed"));
    assert!(said(&h).contains("2 files"), "both files: {}", said(&h));
    assert_eq!(text(&h), MAIN.replace("Basket", "Cart"));

    // Everything saved: the disk has the new name everywhere.
    h.state_mut().run(CommandId::SaveAll);
    until(&mut h, "all saved", |h| h.state().dirty_count() == 0);
    settle(&mut h, 100);
    for (file, was) in [("src/main.rs", MAIN), ("src/basket.rs", BASKET)] {
        assert_eq!(
            std::fs::read_to_string(dir.join(file)).unwrap(),
            was.replace("Basket", "Cart"),
            "{file}"
        );
    }
    drop(h);
    let _ = std::fs::remove_dir_all(&config);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Puts two breakpoints, debugs: the program stops at the first, its values
/// shown, then at the second, then it ends.
fn debug_up_to_a_breakpoint() {
    let dir = project("debug");
    let config = dir.with_extension("config");
    std::fs::write(dir.join("fake-dap.txt"), "breakpoints").unwrap();
    let adapter = fake_in(&dir, "fake-dap");
    let within = dir.clone();
    let mut h = launch(&config, vec![], move |wb| {
        wb.use_no_language_server(Language::Rust);
        wb.use_debug_adapter(adapter, within, Duration::from_secs(20));
    });
    h.state_mut().open_folder(dir.clone());
    h.state_mut().open_path(dir.join("src/main.rs"));
    settle(&mut h, 100);

    // F9 on `basket.add(4)`, and on `println!`.
    go_to(&mut h, "6:5");
    h.key_press(Key::F9);
    go_to(&mut h, "7:5");
    h.key_press(Key::F9);
    h.run();
    let marks = &h.state().active_document().unwrap().breakpoints;
    assert_eq!(marks.lines(), [5, 6]);
    go_to(&mut h, "1:1");

    // F5: it stops at the first, the caret on its line.
    h.key_press(Key::F5);
    until(&mut h, "the first stop", |h| {
        shows(h, "Paused: breakpoint") && shows(h, "where = stop1")
    });
    assert_eq!(caret(&h).0, 5, "the line of the first breakpoint");

    // F5 again: the second.
    h.key_press(Key::F5);
    until(&mut h, "the second stop", |h| shows(h, "where = stop2"));
    assert_eq!(caret(&h).0, 6, "the line of the second breakpoint");

    // And again: the program ends.
    h.key_press(Key::F5);
    until(&mut h, "the end", |h| shows(h, "Debugging session ended."));
    let _ = std::fs::remove_dir_all(&config);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Changes a file, saves it, and commits it from the Git panel.
fn commit_a_change() {
    let dir = project("commit");
    let config = dir.with_extension("config");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .current_dir(&dir)
            .args([
                "-c",
                "user.name=Nora Petit",
                "-c",
                "user.email=nora@example.com",
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    if git(&["init", "-q", "-b", "main"]).is_none() {
        println!("  (no git here: the journey is skipped)");
        return;
    }
    for (key, value) in [
        ("user.name", "Nora Petit"),
        ("user.email", "nora@example.com"),
        ("commit.gpgsign", "false"),
    ] {
        git(&["config", key, value]).unwrap();
    }
    git(&["add", "-A"]).unwrap();
    git(&["commit", "-q", "-m", "The basket"]).unwrap();

    let mut h = launch(&config, vec![], |wb| {
        wb.use_no_language_server(Language::Rust)
    });
    h.state_mut().open_folder(dir.clone());
    h.state_mut().open_path(dir.join("src/main.rs"));
    settle(&mut h, 100);

    // A line more, saved.
    go_to(&mut h, "6:19");
    h.key_press(Key::Enter);
    type_text(&mut h, "basket.add(5);");
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    until(&mut h, "saved", |h| h.state().dirty_count() == 0);
    let changed = MAIN.replace("add(4);\n", "add(4);\n    basket.add(5);\n");
    assert_eq!(
        std::fs::read_to_string(dir.join("src/main.rs")).unwrap(),
        changed
    );

    // The Git panel lists it; a message, Ctrl+Enter.
    // The branch, in the status bar, once Git has been asked.
    until(&mut h, "the branch", |h| {
        shows(h, "main") && !shows(h, "No Git repository")
    });
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::G);
    until(&mut h, "the change listed", |h| {
        !h.state().is_busy() && shows(h, "main.rs") && shows(h, "Commit")
    });
    h.get_by_label_contains("It stays in the history").click();
    h.run();
    type_text(&mut h, "A third thing in the basket");
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    until(&mut h, "the commit", |_| {
        git(&["log", "-1", "--format=%s"]).as_deref() == Some("A third thing in the basket")
    });
    assert_eq!(git(&["status", "--porcelain"]).as_deref(), Some(""));
    assert_eq!(
        git(&["show", "HEAD:src/main.rs"]).unwrap(),
        changed.trim_end()
    );
    assert_eq!(git(&["rev-list", "--count", "HEAD"]).as_deref(), Some("2"));
    // No server was wanted for Rust: none was looked for again.
    assert!(!shows(&h, "rust-analyzer ·"), "a server started");
    let _ = std::fs::remove_dir_all(&config);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Works a while, quits, and launches again: the project, its tabs in
/// their order, the one shown and its caret come back.
fn the_session_comes_back() {
    let dir = project("session");
    let config = dir.with_extension("config");
    let main = dir.join("src/main.rs");
    let basket = dir.join("src/basket.rs");
    let mut h = launch(&config, vec![dir.clone()], |wb| {
        wb.use_no_language_server(Language::Rust)
    });
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h, 100);
    h.state_mut().open_path(main.clone());
    settle(&mut h, 50);
    h.state_mut().open_path(basket.clone());
    settle(&mut h, 50);
    go_to(&mut h, "14:12");
    assert_eq!(caret(&h), (13, 11));
    h.state_mut().quit();
    h.run();
    assert!(h.state().is_closing(), "nothing kept it open");
    drop(h);

    let mut h = launch(&config, vec![], |wb| {
        wb.use_no_language_server(Language::Rust)
    });
    until(&mut h, "the project again", |h| {
        h.state().tree().is_some_and(|t| t.root() == dir) && active(h).is_some()
    });
    let open: Vec<_> = h
        .state()
        .documents()
        .iter()
        .filter_map(|d| d.path.clone())
        .collect();
    assert_eq!(open, [main, basket.clone()], "the tabs, in their order");
    assert_eq!(active(&h), Some(basket));
    assert_eq!(caret(&h), (13, 11), "the caret where it was");
    let _ = std::fs::remove_dir_all(&config);
    let _ = std::fs::remove_dir_all(&dir);
}

fn main() {
    fake_lsp::serve_if_asked();
    fake_dap::serve_if_asked();
    long::work_if_asked();
    let tests = tests![
        open_a_project_and_search_it,
        rename_a_name_everywhere,
        debug_up_to_a_breakpoint,
        commit_a_change,
        the_session_comes_back,
        a_long_day_leaves_nothing_behind,
        killed_at_any_moment_it_finds_its_work,
    ];
    // A name given on the command line runs only the journeys that contain it.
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
