//! The workbench, driven as a person would: clicks, keys, text.

use egui::{Event, Key, Modifiers, Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use vyron_core::{CommandId, Locale};
use vyron_settings::Paths;
use vyron_ui::{Answer, Confirm, Dialogs, Options, Workbench};

/// Dialogs that give prepared answers.
#[derive(Default)]
struct Scripted(VecDeque<Option<PathBuf>>);

impl Dialogs for Scripted {
    fn open_file(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        self.0.pop_front().flatten()
    }
    fn open_folder(&mut self, _: Option<&Path>) -> Option<PathBuf> {
        self.0.pop_front().flatten()
    }
    fn save_file(&mut self, _: Option<&Path>, _: &str) -> Option<PathBuf> {
        self.0.pop_front().flatten()
    }
}

fn temp(name: &str) -> PathBuf {
    // A folder of its own for each call: the tests run side by side.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("vyron-ui-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn harness(mut options: Options, answers: Vec<Option<PathBuf>>) -> Harness<'static, Workbench> {
    options.dialogs = Box::new(Scripted(answers.into()));
    let mut wb = Workbench::new(options);
    wb.change_settings(|s| {
        s.appearance.locale = Some(Locale::En);
        s.editor.cursor_blink = false;
    });
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 800.0))
        .with_max_steps(32)
        .build_ui_state(|ui, wb: &mut Workbench| wb.ui(ui), wb);
    h.run();
    h
}

/// Lets the files thread finish, then draws until the window is still.
fn settle(h: &mut Harness<'static, Workbench>) {
    for _ in 0..20 {
        h.state_mut().wait_until_idle();
        h.run();
        if !h.state().is_busy() {
            break;
        }
    }
}

fn project() -> PathBuf {
    let dir = temp("project");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("target/debug")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
    std::fs::write(
        dir.join("src/main.rs"),
        "fn main() {\r\n    println!(\"hi\");\r\n}\r\n",
    )
    .unwrap();
    dir
}

#[test]
fn starts_on_the_welcome_screen() {
    let h = harness(Options::default(), vec![]);
    h.get_by_label("Code without limits.");
    h.get_by_label("New File");
    assert!(h.state().documents().is_empty());
    assert_eq!(h.state().title(), "VYRON");
}

#[test]
fn types_in_a_new_document_and_undoes() {
    let mut h = harness(Options::default(), vec![]);
    h.get_by_label("New File").click();
    h.run();
    assert_eq!(h.state().documents().len(), 1);
    h.get_by_role_and_label(Role::MultilineTextInput, "Untitled-1");
    h.event(Event::Text("fn main() {".into()));
    h.key_press(Key::Enter);
    h.event(Event::Text("x".into()));
    h.run();
    let text = h.state().active_document().unwrap().buffer.text();
    assert_eq!(text, "fn main() {\nx");
    assert!(h.state().title().starts_with("● Untitled-1"));
    // Undo with the keyboard: the last word typed goes away.
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "fn main() {\n"
    );
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.text(),
        "fn main() {\nx"
    );
    // Arrows, Home, selection.
    h.key_press(Key::Home);
    h.key_press_modifiers(Modifiers::SHIFT, Key::End);
    h.run();
    assert_eq!(
        h.state().active_document().unwrap().buffer.selected_text(),
        "x"
    );
    h.get_by_label("Ln 2, Col 2");
    h.get_by_label("1 selected");
}

#[test]
fn opens_a_project_and_saves_a_file_with_its_line_endings() {
    let dir = project();
    let mut h = harness(Options::default(), vec![Some(dir.clone())]);
    h.state_mut().run(CommandId::OpenFolder);
    settle(&mut h);
    let tree = h.state().tree().expect("a project");
    assert_eq!(tree.name(), dir.file_name().unwrap().to_string_lossy());
    h.get_by_label("▸ src");
    assert!(h.query_by_label("▸ target").is_none(), "target is excluded");
    h.get_by_label("Cargo.toml");

    h.get_by_label("▸ src").click();
    settle(&mut h);
    h.get_by_label("▾ src");
    h.get_by_label("main.rs").click();
    settle(&mut h);
    let doc = h.state().active_document().expect("main.rs is open");
    assert_eq!(doc.buffer.text(), "fn main() {\n    println!(\"hi\");\n}\n");
    h.get_by_label("CRLF");
    h.get_by_label("Rust");
    // The inspector gives the path within the project.
    h.state_mut().run(CommandId::ToggleRightSidebar);
    h.run();
    h.get_by_label(&format!("src{}main.rs", std::path::MAIN_SEPARATOR));

    h.key_press_modifiers(Modifiers::COMMAND, Key::End);
    h.event(Event::Text("// end".into()));
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    settle(&mut h);
    let saved = std::fs::read_to_string(dir.join("src/main.rs")).unwrap();
    assert_eq!(saved, "fn main() {\r\n    println!(\"hi\");\r\n}\r\n// end");
    assert!(!h.state().active_document().unwrap().is_dirty());
    h.get_by_label("main.rs saved.");
}

#[test]
fn asks_before_closing_a_changed_document() {
    let dir = temp("close");
    let mut h = harness(Options::default(), vec![None, Some(dir.join("notes.txt"))]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("draft".into()));
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run();
    let id = h.state().documents()[0].id;
    assert_eq!(h.state().confirm(), Some(Confirm::Close(id)));
    h.get_by_label("Untitled-1 has changes that are not saved.");
    h.get_by_label("Cancel").click();
    h.run();
    assert_eq!(h.state().confirm(), None);
    assert_eq!(h.state().documents().len(), 1);

    // Save, but the dialog is cancelled: nothing closes.
    h.state_mut().run(CommandId::CloseTab);
    h.run();
    h.get_by_label("Save").click();
    settle(&mut h);
    assert_eq!(h.state().documents().len(), 1);

    // Save again, with a place this time: written, then closed.
    h.state_mut().run(CommandId::CloseTab);
    h.run();
    h.get_by_label("Save").click();
    settle(&mut h);
    assert!(h.state().documents().is_empty());
    assert_eq!(
        std::fs::read_to_string(dir.join("notes.txt")).unwrap(),
        "draft"
    );
}

#[test]
fn quitting_asks_about_changes() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::Quit);
    h.run();
    assert!(h.state().is_closing(), "nothing to lose: it closes");

    let mut h = harness(Options::default(), vec![]);
    h.state_mut().run(CommandId::NewFile);
    h.run();
    h.event(Event::Text("x".into()));
    h.run();
    h.state_mut().run(CommandId::Quit);
    h.run();
    assert_eq!(h.state().confirm(), Some(Confirm::Quit));
    h.state_mut().answer(Answer::DontSave);
    h.run();
    assert!(h.state().is_closing());
}

#[test]
fn the_palette_finds_and_runs_commands() {
    let mut h = harness(Options::default(), vec![]);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    assert!(h.state().palette_is_open());
    h.event(Event::Text("new fi".into()));
    h.run();
    assert!(
        h.get_all_by_label_contains("New File").count() >= 2,
        "on the welcome screen and in the palette"
    );
    h.key_press(Key::Enter);
    h.run();
    h.run();
    assert_eq!(h.state().documents().len(), 1, "New file ran");
    assert!(!h.state().palette_is_open());
    // Escape closes it too.
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    h.run();
    assert!(h.state().palette_is_open());
    h.key_press(Key::Escape);
    h.run();
    assert!(!h.state().palette_is_open());
}

#[test]
fn panels_toggle_and_are_remembered() {
    let config = temp("config");
    let paths = Paths::under(&config, &config);
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![],
    );
    assert!(!h.state().settings().layout.right_sidebar);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::B);
    h.run();
    assert!(h.state().settings().layout.right_sidebar);
    h.get_by_label("Inspector").click();
    h.run();
    h.get_by_label("No active document.");
    h.state_mut().run(CommandId::ToggleTheme);
    h.run();
    assert_eq!(h.state().theme().name, "VYRON Light");

    let saved = std::fs::read_to_string(&paths.settings).unwrap();
    assert!(saved.contains("right_sidebar = true"), "{saved}");
    let again = Workbench::new(Options {
        paths: Some(paths),
        ..Options::default()
    });
    assert!(again.settings().layout.right_sidebar);
    assert_eq!(again.theme().name, "VYRON Light");
}

#[test]
fn shows_problems_of_the_settings() {
    let config = temp("broken");
    let paths = Paths::under(&config, &config);
    std::fs::create_dir_all(paths.settings.parent().unwrap()).unwrap();
    std::fs::write(&paths.settings, "[appearance]\nui_scale = \"big\"\n").unwrap();
    let mut h = harness(
        Options {
            paths: Some(paths.clone()),
            ..Options::default()
        },
        vec![],
    );
    assert_eq!(h.state().problems().len(), 1);
    h.get_by_label("⚠ 1").click();
    h.run();
    h.get_by_label("Problems (1)");
    // The broken file is never overwritten by a change.
    h.state_mut().run(CommandId::ToggleBottomPanel);
    h.run();
    assert!(
        std::fs::read_to_string(&paths.settings)
            .unwrap()
            .contains("\"big\"")
    );
}

#[test]
fn refuses_binary_and_large_files() {
    let dir = temp("refuse");
    std::fs::write(dir.join("image.png"), [0x89u8, b'P', b'N', b'G', 0, 0, 0]).unwrap();
    std::fs::write(dir.join("big.log"), vec![b'a'; 2 * 1024 * 1024]).unwrap();
    let mut h = harness(Options::default(), vec![]);
    h.state_mut().change_settings(|s| s.files.large_file_mb = 1);
    h.state_mut().open_path(dir.join("image.png"));
    settle(&mut h);
    assert!(h.state().documents().is_empty());
    assert!(h.state().message().unwrap().text.contains("binary"));
    h.state_mut().open_path(dir.join("big.log"));
    settle(&mut h);
    assert!(h.state().documents().is_empty());
    assert!(h.state().message().unwrap().text.contains("too large"));
}

#[test]
fn speaks_french_and_spanish() {
    let mut h = harness(Options::default(), vec![]);
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::Fr));
    h.run();
    h.get_by_label("Nouveau fichier");
    h.get_by_label("Fichier");
    h.state_mut()
        .change_settings(|s| s.appearance.locale = Some(Locale::Es));
    h.run();
    h.get_by_label("Archivo");
}

/// Draws until `ok`, five seconds at most: Neovim answers from another process.
fn until(h: &mut Harness<'static, Workbench>, what: &str, ok: impl Fn(&Workbench) -> bool) {
    let start = std::time::Instant::now();
    while !ok(h.state()) {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(10),
            "{what}: {:?}",
            h.state().neovim_screen()
        );
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn neovim_mode_edits_with_a_real_neovim() {
    if vyron_nvim::find_program("", &vyron_nvim::NeovideConfig::default()).is_none() {
        eprintln!("no nvim: skipped");
        return;
    }
    let dir = project();
    let mut h = harness(
        Options {
            folder: Some(dir.clone()),
            ..Default::default()
        },
        vec![],
    );
    settle(&mut h);
    h.state_mut()
        .change_settings(|s| s.neovim.args = vec!["--clean".into(), "-n".into()]);
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "Neovim starts", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains('~'))
    });
    assert!(h.state().settings().neovim.enabled, "the choice is kept");
    h.get_by_role_and_label(Role::MultilineTextInput, "Neovim");
    // The explorer opens files in Neovim.
    h.get_by_label("▸ src").click();
    settle(&mut h);
    h.get_by_label("main.rs").click();
    until(&mut h, "the file in Neovim", |wb| {
        wb.neovim_screen().is_some_and(|s| s.contains("println!"))
    });
    // Keys go to Neovim, even those that are shortcuts of VYRON.
    h.get_by_role_and_label(Role::MultilineTextInput, "Neovim")
        .click();
    h.step();
    h.event(Event::Text("ggOhello <vyron>".into()));
    h.key_press(Key::Escape);
    until(&mut h, "the typed text", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| s.starts_with("hello <vyron>"))
    });
    // Ctrl+A is "select all" in VYRON, "increment" in Neovim.
    h.event(Event::Text("Otask 41".into()));
    h.key_press(Key::Escape);
    h.key_press_modifiers(Modifiers::CTRL, Key::A);
    until(&mut h, "Ctrl+A goes to Neovim", |wb| {
        wb.neovim_screen().is_some_and(|s| s.starts_with("task 42"))
    });
    // Back to VYRON: Neovim asks about the changed buffer.
    h.state_mut().run(CommandId::ToggleNeovim);
    until(&mut h, "the question", |wb| {
        wb.neovim_screen()
            .is_some_and(|s| s.contains("Save changes"))
    });
    h.event(Event::Text("N".into()));
    until(&mut h, "Neovim exits", |wb| !wb.neovim_running());
    assert!(!h.state().settings().neovim.enabled);
    assert!(
        std::fs::read_to_string(dir.join("src/main.rs"))
            .unwrap()
            .starts_with("fn main"),
        "nothing saved"
    );
}
